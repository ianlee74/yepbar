//! Ends the Azure CLI together with everything it started.
//! `az.cmd` is a script that starts Python. Ending only the script leaves Python running, and each retry adds another.
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::JobObjects::*,
    },
};

pub struct Job(HANDLE);
// A job handle can be used from any thread.
unsafe impl Send for Job {}
unsafe impl Sync for Job {}

impl Job {
    /// None if Windows refuses. The program then runs as it would without this.
    pub fn holding(child: &tokio::process::Child) -> Option<Self> {
        let process = HANDLE(child.raw_handle()?);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        unsafe {
            let job = Self(CreateJobObjectW(None, PCWSTR::null()).ok()?);
            SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size_of_val(&limits) as u32).ok()?;
            AssignProcessToJobObject(job.0, process).ok()?;
            Some(job)
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{process::Stdio, time::Duration};
    use tokio::io::AsyncReadExt;

    #[tokio::test]
    async fn ending_it_ends_what_it_started() {
        // Like az.cmd: a script that waits for another program, which holds the output open for as long as it runs.
        let mut child = tokio::process::Command::new("cmd").args(["/c", "ping -n 60 127.0.0.1"]).stdout(Stdio::piped()).spawn().unwrap();
        let job = Job::holding(&child).unwrap();
        let mut out = child.stdout.take().unwrap();
        out.read_u8().await.unwrap();
        drop(job);
        let ended = tokio::time::timeout(Duration::from_secs(10), out.read_to_end(&mut vec![])).await;
        assert!(ended.is_ok(), "the inner program is still running");
    }
}
