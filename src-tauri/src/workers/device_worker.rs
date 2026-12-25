//! Linux device work that does not require GTK or a GVolumeMonitor handle.
use crate::{
    common::operation_queue::{OperationPermit, OperationQueue},
    smb,
};
use tauri::{async_runtime::Sender, WebviewWindow};

use gio::glib::{MainContext, MainLoop};
use std::sync::OnceLock;

fn context() -> &'static MainContext {
    static CONTEXT: OnceLock<MainContext> = OnceLock::new();
    CONTEXT.get_or_init(|| {
        let context = MainContext::new();
        let worker = context.clone();
        std::thread::Builder::new()
            .name("sfm-devices".into())
            .spawn(move || {
                worker
                    .with_thread_default(|| MainLoop::new(Some(&worker), false).run())
                    .expect("private device context");
            })
            .expect("start device worker");
        context
    })
}

// MainContext::invoke can execute inline before the worker acquires its context.
// Attaching a task always runs it on the thread driving the loop.
pub async fn resolve<T: Send + 'static>(
    task: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    context()
        .spawn(async move { task() })
        .await
        .map_err(|e| e.to_string())
}

pub fn post(task: impl FnOnce() + Send + 'static) {
    context().spawn(async move { task() });
}

type Reply<T> = Sender<Result<T, String>>;

pub async fn run<T: Send + 'static>(
    start: impl FnOnce(Reply<T>, OperationPermit) + Send + 'static,
) -> Result<T, String> {
    static OPERATIONS: std::sync::OnceLock<OperationQueue> = std::sync::OnceLock::new();
    let permit = OPERATIONS
        .get_or_init(OperationQueue::default)
        .try_start()
        .map_err(|_| "Another device operation is in progress.".to_owned())?;
    let (sender, mut receiver) = tauri::async_runtime::channel(1);
    post(move || start(sender, permit));
    receiver
        .recv()
        .await
        .ok_or_else(|| "The device operation did not finish.".to_owned())?
}

pub fn with_parent<T: Send + 'static>(
    window: WebviewWindow,
    sender: Reply<T>,
    start: impl FnOnce(gtk::ApplicationWindow, Reply<T>) + Send + 'static,
) {
    let app_window = window.clone();
    let failure = sender.clone();
    if let Err(error) = window.run_on_main_thread(move || match app_window.gtk_window() {
        Ok(parent) => start(parent, sender),
        Err(error) => {
            let _ = sender.try_send(Err(error.to_string()));
        }
    }) {
        let _ = failure.try_send(Err(error.to_string()));
    }
}

pub async fn connect(
    window: WebviewWindow,
    uri: tauri::Url,
    reconnect: bool,
    password: Option<String>,
) -> Result<Option<String>, String> {
    use gio::prelude::*;
    let is_smb = uri.scheme() == "smb";
    let username = if is_smb {
        percent_encoding::percent_decode_str(uri.username())
            .decode_utf8()
            .map_err(|_| "Invalid SMB username.")?
            .into_owned()
    } else {
        String::new()
    };
    run(move |sender, permit| {
        let file = gio::File::for_uri(uri.as_str());
        let password = password.filter(|value| !value.is_empty());
        let interactive = !reconnect && password.is_none();
        let begin = move |parent: Option<gtk::ApplicationWindow>, sender: Reply<Option<String>>| {
            let auth = std::rc::Rc::new(std::cell::Cell::new(smb::Auth::Initial));
            let operation = if reconnect {
                None
            } else if is_smb {
                let operation = if password.is_some() {
                    gio::MountOperation::new()
                } else {
                    gtk::MountOperation::new(parent.as_ref()).upcast()
                };
                smb::configure(&operation, &username, password, auth.clone());
                Some(operation)
            } else if let Some(password) = password {
                let operation = gio::MountOperation::new();
                let password = std::cell::Cell::new(Some(password));
                operation.connect_ask_password(move |operation, _, user, domain, flags| {
                    if let Some(password) = password.take().filter(|_| {
                        flags.contains(gio::AskPasswordFlags::NEED_PASSWORD)
                            && (!flags.contains(gio::AskPasswordFlags::NEED_USERNAME)
                                || !user.is_empty())
                    }) {
                        operation.set_username(Some(user));
                        operation.set_domain(Some(domain));
                        operation.set_password(Some(&password));
                        operation.set_password_save(gio::PasswordSave::Never);
                        operation.reply(gio::MountOperationResult::Handled);
                    } else {
                        operation.reply(gio::MountOperationResult::Aborted);
                    }
                });
                Some(operation)
            } else {
                Some(gtk::MountOperation::new(parent.as_ref()).upcast())
            };
            let cancellable = gio::Cancellable::new();
            let deadline = cancellable.clone();
            let timeout = MainContext::ref_thread_default().spawn_local(async move {
                gio::glib::timeout_future(std::time::Duration::from_secs(if reconnect {
                    8
                } else {
                    60
                }))
                .await;
                deadline.cancel();
            });
            let target = file.clone();
            let cancel_mount = cancellable.clone();
            file.mount_enclosing_volume(
                gio::MountMountFlags::NONE,
                operation.as_ref(),
                Some(&cancel_mount),
                move |result| {
                    timeout.abort();
                    let result = result
                        .or_else(|error| {
                            if error.matches(gio::IOErrorEnum::AlreadyMounted) {
                                Ok(())
                            } else {
                                Err(error)
                            }
                        })
                        .map_err(|error| {
                            if cancellable.is_cancelled() {
                                "Connection timed out.".to_owned()
                            } else if is_smb {
                                smb::message(auth.get(), &error)
                            } else {
                                error.message().to_string()
                            }
                        });
                    post(move || {
                        let result = result.map(|()| {
                            Some(
                                target
                                    .path()
                                    .and_then(|path| path.into_os_string().into_string().ok())
                                    .unwrap_or_else(|| target.uri().to_string()),
                            )
                        });
                        drop(permit);
                        let _ = sender.try_send(result);
                    });
                },
            );
        };
        if interactive {
            with_parent(window, sender, move |parent, sender| {
                begin(Some(parent), sender)
            });
        } else {
            begin(None, sender);
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{thread, time::Duration};

    #[test]
    fn device_operations_are_exclusive_and_release_after_failure() {
        tauri::async_runtime::block_on(async {
            let (started, wait) = std::sync::mpsc::channel();
            let first = tauri::async_runtime::spawn(run(move |sender: Reply<()>, permit| {
                started.send((sender, permit)).unwrap();
            }));
            let (sender, permit) = wait.recv_timeout(Duration::from_secs(3)).unwrap();
            assert!(run::<()>(|_, _| panic!("concurrent device operation"))
                .await
                .unwrap_err()
                .contains("in progress"));
            drop(permit);
            drop(sender);
            assert!(first.await.unwrap().is_err());
            run(|sender, _| sender.try_send(Ok(())).unwrap())
                .await
                .unwrap();
        });
    }

    #[test]
    fn device_tasks_and_deadlines_run_on_the_private_loop() {
        let (send, recv) = std::sync::mpsc::channel();
        let caller = thread::current().id();
        post(move || {
            let worker = thread::current().id();
            let current = MainContext::ref_thread_default();
            current.spawn_local(async move {
                gio::glib::timeout_future(Duration::from_millis(5)).await;
                send.send((
                    worker,
                    thread::current().id(),
                    MainContext::ref_thread_default(),
                ))
                .unwrap();
            });
        });
        let (worker, callback, current) = recv.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_ne!(caller, worker);
        assert_eq!(worker, callback);
        assert_eq!(current, *context());
        assert_ne!(current, MainContext::default());
    }
}
