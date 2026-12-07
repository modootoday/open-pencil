use std::io::{self, BufRead, Write};

use open_pencil_core::DocumentEngine;
use open_pencil_lua::PluginHostApi;

use crate::McpServer;

impl<D: DocumentEngine, P: PluginHostApi> McpServer<D, P> {
    pub fn serve_io<R: BufRead, W: Write>(&self, reader: R, mut writer: W) -> io::Result<()> {
        for line_result in reader.lines() {
            let line = line_result?;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(response) = self.handle_line(trimmed) {
                writeln!(writer, "{response}")?;
                writer.flush()?;
            }
        }
        Ok(())
    }

    pub fn serve_stdio(&self) -> io::Result<()> {
        let stdin = io::stdin();
        let stdout = io::stdout();
        let reader = stdin.lock();
        let writer = stdout.lock();
        self.serve_io(reader, writer)
    }
}
