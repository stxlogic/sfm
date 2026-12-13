//! Run potentially blocking filesystem and decoder calls outside the UI process.
//! One request owns a worker until it replies. Aborting a request drops its
//! worker, so a blocked read cannot consume one of the four slots indefinitely.
use super::image_preview::{read_cached, PreviewPermit};
use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdout, Command};
use tokio::sync::oneshot;

pub const ARG: &str = "--sfm-preview-worker";
const DEADLINE: Duration = Duration::from_secs(7);
// Each native raster loader may also own helper processes. Let four requests
// queue across windows but run only two decoders, then release them promptly.
static DECODERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
const IDLE: Duration = Duration::from_secs(1);
const MAX_REPLY: u64 = 1_500_000;

pub fn serve() -> io::Result<()> {
    let cache = dirs::cache_dir().map(|root| root.join("sfm/thumbnails-v1"));
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    loop {
        let mut line = String::new();
        // Escaped JSON allows filenames containing newlines.
        if std::io::Read::take(&mut input, 400_000).read_line(&mut line)? == 0 {
            return Ok(());
        }
        let path: String = serde_json::from_str(&line)?;
        crate::validate_local_path(&path).map_err(io::Error::other)?;
        let preview = read_cached(Path::new(&path), cache.as_deref());
        writeln!(output, "{}", preview.as_deref().unwrap_or(""))?;
        output.flush()?;
    }
}

struct Worker {
    child: Child,
    output: BufReader<ChildStdout>,
}

#[derive(Default)]
struct Pool {
    workers: Vec<(Instant, Worker)>,
    scheduled: bool,
}
static POOL: Mutex<Pool> = Mutex::new(Pool {
    workers: Vec::new(),
    scheduled: false,
});

impl Worker {
    fn start(mut command: Command) -> io::Result<Self> {
        #[cfg(windows)]
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
        let mut child = command
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let output = BufReader::new(child.stdout.take().unwrap());
        Ok(Self { child, output })
    }

    async fn request(&mut self, path: &str) -> io::Result<Option<String>> {
        let mut input = serde_json::to_vec(path)?;
        input.push(b'\n');
        self.child.stdin.as_mut().unwrap().write_all(&input).await?;
        let mut data = String::new();
        (&mut self.output)
            .take(MAX_REPLY + 1)
            .read_line(&mut data)
            .await?;
        if data.pop() != Some('\n') {
            return Err(io::Error::other("Invalid preview response"));
        }
        Ok((!data.is_empty()).then_some(data))
    }
}

#[derive(Default)]
pub struct Requests(Mutex<HashMap<u64, oneshot::Sender<()>>>);

impl Requests {
    pub fn cancel(&self, id: u64) {
        self.0.lock().unwrap().remove(&id);
    }

    pub fn clear(&self) {
        self.0.lock().unwrap().clear();
    }

    pub async fn run(&self, id: u64, path: &str) -> io::Result<Option<String>> {
        let Some(_permit) = PreviewPermit::acquire() else {
            return Ok(None);
        };
        self.run_timed(id, DEADLINE, async {
            let _decoder = DECODERS.acquire().await.unwrap();
            let idle = POOL.lock().unwrap().workers.pop();
            let mut worker = match idle {
                Some((_, worker)) => worker,
                None => {
                    let mut command = Command::new(std::env::current_exe()?);
                    command.arg(ARG);
                    Worker::start(command)?
                }
            };
            let preview = worker.request(path).await?;
            Self::recycle(worker);
            Ok(preview)
        })
        .await
    }

    async fn run_timed(
        &self,
        id: u64,
        deadline: Duration,
        work: impl std::future::Future<Output = io::Result<Option<String>>>,
    ) -> io::Result<Option<String>> {
        let (sender, stopped) = oneshot::channel();
        {
            let mut jobs = self.0.lock().unwrap();
            if jobs.contains_key(&id) {
                return Err(io::Error::other("Duplicate preview request"));
            }
            jobs.insert(id, sender);
        }
        let result = tokio::select! {
            _ = stopped => return Ok(None),
            response = tokio::time::timeout(deadline, work) => response,
        };
        self.cancel(id);
        result.unwrap_or(Ok(None))
    }

    fn recycle(worker: Worker) {
        let mut idle = POOL.lock().unwrap();
        idle.workers.push((Instant::now(), worker));
        if !idle.scheduled {
            idle.scheduled = true;
            tokio::spawn(async {
                loop {
                    tokio::time::sleep(IDLE).await;
                    let mut idle = POOL.lock().unwrap();
                    idle.workers.retain(|(last, _)| last.elapsed() < IDLE);
                    if idle.workers.is_empty() {
                        idle.scheduled = false;
                        break;
                    }
                }
            });
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    fn blocked_worker() -> Worker {
        let mut command = Command::new("/usr/bin/sleep");
        command.arg("30");
        Worker::start(command).unwrap()
    }

    #[tokio::test]
    async fn stalled_workers_release_on_timeout_cancel_and_close() {
        let jobs = Requests::default();
        for action in ["timeout", "cancel", "close"] {
            let mut worker = blocked_worker();
            let pid = worker.child.id().unwrap();
            let limit = if action == "timeout" {
                Duration::from_millis(50)
            } else {
                DEADLINE
            };
            let run = jobs.run_timed(
                42,
                limit,
                async move { worker.request("/tmp/test.png").await },
            );
            let stop = async {
                tokio::task::yield_now().await;
                assert!(jobs.0.lock().unwrap().contains_key(&42));
                match action {
                    "cancel" => jobs.cancel(42),
                    "close" => jobs.clear(),
                    _ => (),
                }
            };
            tokio::time::timeout(Duration::from_secs(2), async {
                let (result, ()) = tokio::join!(run, stop);
                assert!(result.unwrap().is_none());
                assert!(jobs.0.lock().unwrap().is_empty());
                while Path::new(&format!("/proc/{pid}")).exists() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
        }
    }
}
