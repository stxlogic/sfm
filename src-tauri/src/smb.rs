use gio::{prelude::*, AskPasswordFlags as Flags, MountOperation, MountOperationResult as Reply};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Auth {
    #[default]
    Initial,
    Submitted,
    Retry,
    MissingUser,
    Cancelled,
}

pub fn configure(
    operation: &MountOperation,
    username: &str,
    password: Option<String>,
    state: Rc<Cell<Auth>>,
) {
    let password = Cell::new(password);
    let submitted = state.clone();
    operation.connect_reply(move |_, result| match result {
        Reply::Handled => submitted.set(Auth::Submitted),
        Reply::Aborted if submitted.get() == Auth::Initial => submitted.set(Auth::Cancelled),
        _ => {}
    });
    let username = username.to_owned();
    operation.connect_ask_password(move |op, _, default_user, default_domain, flags| {
        // GTK's default handler opens a dialog. Only let it handle the first interactive request.
        if state.get() != Auth::Initial {
            op.stop_signal_emission_by_name("ask-password");
            state.set(Auth::Retry);
            op.reply(Reply::Aborted);
            return;
        }
        let Some(secret) = password.take() else {
            return;
        };
        op.stop_signal_emission_by_name("ask-password");
        let (domain, user) = username
            .split_once(['\\', ';'])
            .unwrap_or((default_domain, &username));
        let user = if user.is_empty() { default_user } else { user };
        if user.is_empty() && flags.contains(Flags::NEED_USERNAME) {
            state.set(Auth::MissingUser);
            op.reply(Reply::Aborted);
            return;
        }
        op.set_anonymous(false);
        op.set_username(Some(user));
        op.set_domain(Some(domain));
        op.set_password(Some(&secret));
        op.set_password_save(gio::PasswordSave::Never);
        op.reply(Reply::Handled);
    });
}

pub fn message(state: Auth, error: &gtk::glib::Error) -> String {
    use gio::IOErrorEnum::*;
    match state {
        Auth::Retry => "Authentication failed. Check your username, password and domain.",
        Auth::MissingUser => "Enter a username with your password.",
        Auth::Cancelled => "Connection cancelled.",
        _ => match error.kind::<gio::IOErrorEnum>() {
            Some(TimedOut) => "Connection timed out.",
            Some(HostUnreachable | NetworkUnreachable | ConnectionRefused | HostNotFound) => {
                "Could not reach the server."
            }
            Some(NotFound) => "The requested network share or folder was not found.",
            Some(PermissionDenied) => {
                "Access denied. Check your credentials and share permissions."
            }
            _ => error.message(),
        },
    }
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(op: &MountOperation) {
        let flags = Flags::NEED_USERNAME | Flags::NEED_PASSWORD;
        op.emit_by_name::<()>("ask-password", &[&"Login", &"", &"WORKGROUP", &flags]);
    }

    fn failure(state: &Cell<Auth>) -> String {
        message(
            state.get(),
            &gtk::glib::Error::new(gio::IOErrorEnum::Failed, "Password dialog cancelled"),
        )
    }

    #[test]
    fn supplied_credentials_override_empty_defaults_and_retry_is_not_cancel() {
        let state = Rc::new(Cell::default());
        let op = MountOperation::new();
        configure(
            &op,
            r"OFFICE\Test User",
            Some("fixture".into()),
            state.clone(),
        );
        ask(&op);
        assert_eq!(op.username().as_deref(), Some("Test User"));
        assert_eq!(op.domain().as_deref(), Some("OFFICE"));
        assert_eq!(op.password().as_deref(), Some("fixture"));
        assert!(state.get() == Auth::Submitted);
        ask(&op);
        assert!(failure(&state).starts_with("Authentication failed"));
    }

    #[test]
    fn missing_username_has_actionable_error() {
        let state = Rc::new(Cell::default());
        let op = MountOperation::new();
        configure(&op, "", Some("fixture".into()), state.clone());
        ask(&op);
        assert_eq!(failure(&state), "Enter a username with your password.");
    }

    #[test]
    fn interactive_retry_stops_before_dialog_handler_and_cancel_is_distinct() {
        for reply in [Reply::Handled, Reply::Aborted] {
            let state = Rc::new(Cell::default());
            let op = MountOperation::new();
            configure(&op, "", None, state.clone());
            let prompts = Rc::new(Cell::new(0));
            let count = prompts.clone();
            op.connect_ask_password(move |op, _, _, _, _| {
                op.stop_signal_emission_by_name("ask-password");
                count.set(count.get() + 1);
                op.reply(reply);
            });
            ask(&op);
            if reply == Reply::Handled {
                ask(&op);
                assert!(failure(&state).starts_with("Authentication failed"));
            } else {
                assert_eq!(failure(&state), "Connection cancelled.");
            }
            assert_eq!(prompts.get(), 1);
        }
    }

    #[test]
    fn provider_failures_preserve_unknown_details() {
        use gio::IOErrorEnum::*;
        for (code, prefix) in [
            (TimedOut, "Connection timed out"),
            (NetworkUnreachable, "Could not reach"),
            (NotFound, "The requested"),
            (PermissionDenied, "Access denied"),
            (Failed, "Provider detail"),
        ] {
            let err = gtk::glib::Error::new(code, "Provider detail");
            assert!(message(Auth::Submitted, &err).starts_with(prefix));
        }
    }
}
