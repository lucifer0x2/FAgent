//! IME debug log: every `WindowEvent::Ime` the window receives, before egui sees it,
//! printed to stderr and kept for the on-screen overlay, so composition (marked text)
//! and the final commit can be checked by hand with any input source.
use std::collections::VecDeque;
use winit::event::Ime;

const KEEP: usize = 14;

#[derive(Default)]
pub struct ImeLog {
    lines: VecDeque<String>,
    pub preedits: usize,
    pub commits: usize,
}

impl ImeLog {
    pub fn record(&mut self, ime: &Ime) {
        let line = match ime {
            Ime::Enabled => "enabled".to_owned(),
            Ime::Disabled => "disabled".to_owned(),
            Ime::Preedit(text, cursor) => {
                self.preedits += 1;
                format!("preedit {text:?} cursor={cursor:?}")
            }
            Ime::Commit(text) => {
                self.commits += 1;
                format!("commit {text:?} {}", code_points(text))
            }
        };
        eprintln!("ime {line}");
        if self.lines.len() == KEEP {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }

    pub fn lines(&self) -> impl Iterator<Item = &String> {
        self.lines.iter()
    }
}

/// `U+0076 U+0069 …`: shows whether a commit is precomposed (NFC) or decomposed.
pub fn code_points(text: &str) -> String {
    text.chars()
        .map(|c| format!("U+{:04X}", c as u32))
        .collect::<Vec<_>>()
        .join(" ")
}
