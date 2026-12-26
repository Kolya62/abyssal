// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The dedicated server that the launcher starts: `abyssal server` as a child process
//! (`docs/ARCHITECTURE.md` §14). It lives as long as the launcher: nobody could stop a server
//! that has no window and no console.

use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Stdio};

/// The server of the launcher, if one was started.
#[derive(Debug, Default)]
pub struct Server {
    child: Option<Child>,
    /// The last one ended by itself with an error, e.g. because its port is taken.
    pub failed: bool,
}

impl Server {
    /// Starts the server with the settings of this file. One at a time.
    pub fn start(&mut self, exe: &Path, settings: &Path) -> std::io::Result<()> {
        if self.running() {
            return Ok(());
        }
        let child = Command::new(exe)
            .arg("server")
            .arg("--config")
            .arg(settings)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        self.child = Some(child);
        self.failed = false;
        Ok(())
    }

    /// Whether it runs now.
    pub fn running(&mut self) -> bool {
        let Some(child) = &mut self.child else {
            return false;
        };
        match child.try_wait() {
            Ok(None) => return true,
            Ok(Some(status)) => self.failed = !status.success(),
            Err(e) => tracing::warn!("the server cannot be asked: {e}"),
        }
        self.child = None;
        false
    }

    /// Tells it to stop, as its console would. It saves and says goodbye to the players.
    pub fn stop(&mut self) {
        if let Some(input) = self.child.as_mut().and_then(|c| c.stdin.as_mut())
            && let Err(e) = input.write_all(b"quit\n").and_then(|()| input.flush())
        {
            tracing::warn!("the server does not listen: {e}");
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    /// A folder with a program that ends well when it reads `quit`, in the place of the server.
    fn stand_in(name: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let folder =
            std::env::temp_dir().join(format!("abyssal-server-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join("program");
        std::fs::write(
            &program,
            "#!/bin/sh\necho \"$@\" > \"$3.args\"\nread line\n[ \"$line\" = quit ]\n",
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        folder
    }

    fn wait(server: &mut Server) {
        let begin = Instant::now();
        while server.running() {
            assert!(begin.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn starts_once_and_stops_when_told() {
        let folder = stand_in("stops");
        let settings = folder.join("config.toml");
        let mut server = Server::default();
        assert!(!server.running());
        server.start(&folder.join("program"), &settings).unwrap();
        assert!(server.running());
        // A second start leaves the first alone.
        let first = server.child.as_ref().map(Child::id);
        server.start(&folder.join("program"), &settings).unwrap();
        assert_eq!(server.child.as_ref().map(Child::id), first);
        server.stop();
        wait(&mut server);
        assert!(!server.failed);
        let args = std::fs::read_to_string(folder.join("config.toml.args")).unwrap();
        assert!(args.starts_with("server --config "), "{args}");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_error_of_the_server_is_seen() {
        let folder = stand_in("fails");
        let mut server = Server::default();
        server
            .start(&folder.join("program"), &folder.join("config.toml"))
            .unwrap();
        // Its input ends without the word.
        drop(server.child.as_mut().unwrap().stdin.take());
        wait(&mut server);
        assert!(server.failed);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_missing_program_is_an_error() {
        let mut server = Server::default();
        let nowhere = Path::new("/nowhere/abyssal");
        assert!(server.start(nowhere, nowhere).is_err());
        assert!(!server.running());
    }
}
