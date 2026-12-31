//! A server as a program of its own, as an operator starts it.

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, ExitStatus, Stdio};

/// Dropping it ends the program.
pub struct ServerProgram {
    child: Child,
    /// Where its interface is served.
    pub address: String,
}

impl ServerProgram {
    /// The program on this machine file and its simulated ring, on any free port. Returns once it
    /// serves.
    pub fn on_a_simulated_ring(program: &str, machine_file: &str) -> ServerProgram {
        ServerProgram::logging(program, machine_file, "off")
    }

    /// The same with this filter of its log's lines.
    pub fn logging(program: &str, machine_file: &str, log: &str) -> ServerProgram {
        let mut child = Command::new(program)
            .args([machine_file, "--sim", "--address", "127.0.0.1:0"])
            .env("RUST_LOG", log)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the program starts");
        // The server prints its address once the ring is up.
        let mut printed = String::new();
        BufReader::new(child.stdout.take().expect("piped")).read_line(&mut printed).expect("a line");
        let address = printed.trim().rsplit(' ').next().expect("the server printed its address").to_owned();
        ServerProgram { child, address }
    }

    /// What it has logged. Ends it.
    pub fn logged(mut self) -> String {
        self.child.kill().expect("it runs");
        let mut written = String::new();
        self.child.stderr.take().expect("piped").read_to_string(&mut written).expect("text");
        written
    }

    /// Asks it to end, as its supervisor does, and waits for it.
    pub fn ended(mut self) -> ExitStatus {
        let asked = Command::new("kill").args(["-TERM", &self.child.id().to_string()]).status();
        assert!(asked.expect("kill runs").success());
        self.child.wait().expect("it is a child of the test")
    }
}

impl Drop for ServerProgram {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
