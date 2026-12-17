//! A note: plain data, nothing about widgets or windows.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// Never reused, so a window keeps meaning the same note while others are added and
    /// deleted.
    pub id: u32,
    pub title: String,
    pub body: String,
}

impl Note {
    /// The title to show: a note with none still needs a name in a list and on a window.
    pub fn display_title(&self) -> &str {
        match self.title.trim() {
            "" => "Untitled",
            title => title,
        }
    }

    /// The body's first line, for a list.
    pub fn preview(&self) -> &str {
        self.body.lines().next().unwrap_or("").trim()
    }
}
