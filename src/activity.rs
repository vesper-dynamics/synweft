//! One local activity owns the replica, anchored discussion and pending review.
use bd_collaboration::{
    Activity, ActivityRecord, ContextWindow, Contribution, Cursor, EntityRef, Journal, Participant,
    Provenance, SavedPassage, Store,
};
use bd_editor::{
    Bias,
    buffer::Actor,
    document::{
        Document, Proposal, Selection, Snapshot,
        replica::{Anchor, Replica},
    },
};

pub(crate) const BEFORE: &str = r#"    format!("Welcome, {name}.")"#;
pub(crate) const AFTER: &str = r#"    match name.trim() {
        "" => "Welcome.".into(),
        name => format!("Welcome, {name}."),
    }"#;
const SAMPLE: &str = r#"fn greeting(name: &str) -> String {
    format!("Welcome, {name}.")
}

fn main() {
    println!("{}", greeting("Ada"));
}"#;

use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

struct Passage {
    start: Anchor,
    end: Anchor,
    quote: String,
}

pub(crate) struct Session {
    replica: Replica,
    pub selection: Selection,
    pub note_selection: Selection,
    pending: Option<Passage>,
    passages: Vec<Passage>,
    pub composer: String,
    posted: bool,
    pub activity_id: Activity,
    pub journal: Journal,
    pub window: ContextWindow,
    target: Anchor,
    message: Option<Cursor>,
    pub source: Option<crate::files::Source>,
    proposal: Option<Proposal>,
    pub decision: Option<bool>,
}

impl Session {
    pub fn import(path: &std::path::Path) -> Result<Self, &'static str> {
        let (source, text) = crate::files::read(path)?;
        let seed = Document::new(&text)
            .map_err(|_| "Unsupported text controls")?
            .snapshot();
        if seed.lines() > 2048 {
            return Err("Choose a file with up to 2048 lines");
        }
        let replica = Replica::new(seed, 1);
        let target = replica
            .anchor(0, Bias::Left)
            .map_err(|_| "Cannot anchor file")?;
        let activity_id = Activity(1);
        let mut window = ContextWindow::new(activity_id, 1, source.name.clone(), 12);
        window.include(
            format!("doc:{}", source.name),
            EntityRef::Document {
                id: source.name.clone(),
                revision: 0,
            },
            source.name.clone(),
            true,
            100,
        );
        Ok(Self {
            source: Some(source),
            replica,
            target,
            message: None,
            proposal: None,
            decision: None,
            activity_id,
            journal: Journal::new(activity_id),
            window,
            selection: Selection::default(),
            note_selection: Selection::default(),
            composer: String::new(),
            posted: false,
            pending: None,
            passages: Vec::new(),
        })
    }

    pub fn name(&self) -> &str {
        self.source
            .as_ref()
            .map_or("greeting.rs", |source| &source.name)
    }

    pub fn sample() -> Result<Self, &'static str> {
        let seed = Document::new(SAMPLE)
            .map_err(|_| "Invalid sample")?
            .snapshot();
        let start = seed.offset(1).ok_or("Missing greeting")?;
        let target_end = start + BEFORE.len();
        let replica = Replica::new(seed, 1);
        let proposal = replica
            .snapshot()
            .propose(Actor::Assistant, vec![(start..target_end, AFTER.into())])
            .map_err(|_| "Invalid suggestion")?;
        let target = replica
            .anchor(start, Bias::Left)
            .map_err(|_| "Invalid anchor")?;
        let activity_id = Activity(1);
        let mut journal = Journal::new(activity_id);
        let mut window = ContextWindow::new(activity_id, 1, "greeting.rs", 12);
        window.include(
            "doc:greeting.rs",
            EntityRef::Document {
                id: "greeting.rs".into(),
                revision: 0,
            },
            "greeting.rs",
            true,
            100,
        );
        let mut post = |author, text: &str| {
            journal
                .append(
                    author,
                    None,
                    Contribution::Message {
                        text: text.into(),
                        target: Some(1),
                    },
                )
                .map_err(|_| "Invalid discussion")
        };
        post(
            Participant::Person(1),
            "What happens if someone leaves their name blank?",
        )?;
        let message = post(
            Participant::Agent(1),
            "They’ll see “Welcome, .” I’d trim the name and use “Welcome.” when it’s empty. I’ve drafted the change.",
        )?;
        window.link(
            EntityRef::Event(message),
            EntityRef::Anchor {
                document: "greeting.rs".into(),
                target: 1,
            },
            "proposes",
            Provenance::Explicit,
            None,
        );
        Ok(Self {
            replica,
            selection: Selection::at(target_end),
            note_selection: Selection::default(),
            pending: None,
            passages: Vec::new(),
            composer: String::new(),
            activity_id,
            journal,
            window,
            target,
            posted: false,
            message: Some(message),
            source: None,
            proposal: Some(proposal),
            decision: None,
        })
    }

    pub fn snapshot(&self) -> Snapshot {
        self.replica.snapshot()
    }

    pub fn target(&self) -> Result<usize, &'static str> {
        self.replica
            .resolve(&self.target)
            .map_err(|_| "Original location unavailable")
    }

    pub fn stale(&self) -> bool {
        self.proposal
            .as_ref()
            .is_some_and(|proposal| proposal.base().revision() != self.snapshot().revision())
    }

    pub fn edit(&mut self, start: usize, end: usize, text: &str) -> Result<(), &'static str> {
        let before = self.snapshot();
        if end < start || end > before.bytes() {
            return Err("Invalid range");
        }
        if before.bytes() - (end - start) + text.len() > crate::files::LIMIT {
            return Err("Draft limited to 64 KiB");
        }
        let deleted = before.position(end).ok_or("Invalid end")?.0
            - before.position(start).ok_or("Invalid start")?.0;
        let lines = before.lines() - deleted + text.matches('\n').count();
        if self.source.as_ref().is_some_and(|s| s.crlf)
            && before.bytes() - (end - start) + text.len() + lines - 1 > crate::files::LIMIT
        {
            return Err("Draft including CRLF limited to 64 KiB");
        }
        if lines > 2048 {
            return Err("Draft limited to 2048 lines");
        }
        let change = self
            .snapshot()
            .propose(Actor::Human, vec![(start..end, text.into())])
            .map_err(|_| "Cannot insert that text")?;
        self.replica
            .apply(change)
            .map_err(|_| "Edit refused. Check history capacity.")?;
        self.selection = Selection::at(self.snapshot().snap(start + text.len(), Bias::Right));
        Ok(())
    }

    pub fn undo(&mut self, redo: bool) -> Result<(), &'static str> {
        let caret = self
            .replica
            .anchor(self.selection.head, Bias::Left)
            .map_err(|_| "Invalid position")?;
        if redo {
            self.replica.redo()
        } else {
            self.replica.undo()
        }
        .map_err(|_| "History is full")?;
        self.selection = Selection::at(
            self.replica
                .resolve(&caret)
                .map_err(|_| "Position unavailable")?,
        );
        Ok(())
    }

    // Journal target 1 belongs to the sample. Reserve 0 for the unposted preview.
    pub fn discuss(&mut self) -> Result<(), &'static str> {
        let range = self.selection.range();
        if !range.is_empty() {
            let text = self
                .snapshot()
                .read(range.clone())
                .ok_or("Invalid selection")?;
            self.pending = Some(Passage {
                start: self
                    .replica
                    .anchor(range.start, Bias::Right)
                    .map_err(|_| "Invalid start")?,
                end: self
                    .replica
                    .anchor(range.end, Bias::Left)
                    .map_err(|_| "Invalid end")?,
                quote: text
                    .graphemes(true)
                    .take(36)
                    .collect::<String>()
                    .replace(['\n', '\t'], " "),
            });
        }
        Ok(())
    }

    pub fn detach(&mut self) {
        self.pending = None;
    }

    fn passage(&self, id: u64) -> Option<&Passage> {
        if id == 0 {
            self.pending.as_ref()
        } else {
            self.passages.get(id.checked_sub(2)? as usize)
        }
    }

    pub fn posted_passages(&self) -> std::ops::Range<u64> {
        2..2 + self.passages.len() as u64
    }

    pub fn latest(&self) -> u64 {
        if self.pending.is_some() {
            0
        } else {
            self.passages.len() as u64 + 1
        }
    }

    pub fn location(&self, id: u64) -> Option<Range<usize>> {
        if id == 1 {
            let at = self.target().ok()?;
            return Some(at..at);
        }
        let passage = self.passage(id)?;
        let start = self.replica.resolve(&passage.start).ok()?;
        let end = self.replica.resolve(&passage.end).ok()?;
        Some(start..end.max(start))
    }

    pub fn reference(&self, id: u64) -> Option<String> {
        let passage = self.passage(id)?;
        let label = match self.location(id) {
            Some(r) if !r.is_empty() => {
                let (line, _) = self.snapshot().position(r.start)?;
                format!("L{}", line + 1)
            }
            _ => "Removed".into(),
        };
        Some(format!("{label}   “{}”", passage.quote))
    }

    pub fn has_notes(&self) -> bool {
        self.posted || !self.composer.is_empty()
    }

    pub fn post(&mut self) -> Result<(), &'static str> {
        if self.journal.remaining() <= usize::from(self.proposal.is_some()) {
            return Err("No room for more notes");
        }
        let target_id = self
            .pending
            .as_ref()
            .map(|_| self.passages.len() as u64 + 2);
        let note = Contribution::Message {
            text: self.composer.clone(),
            target: target_id,
        };
        let cursor = self
            .journal
            .append(Participant::Person(1), None, note)
            .map_err(|_| "Enter a note of 1–4096 bytes")?;
        if let Some(passage) = self.pending.take() {
            if let Some(id) = target_id {
                let doc = self.name().to_owned();
                self.window.include(
                    format!("anchor:{id}"),
                    EntityRef::Anchor {
                        document: doc.clone(),
                        target: id,
                    },
                    passage.quote.clone(),
                    false,
                    60,
                );
                self.window.link(
                    EntityRef::Event(cursor),
                    EntityRef::Anchor {
                        document: doc,
                        target: id,
                    },
                    "discusses",
                    Provenance::Explicit,
                    None,
                );
            }
            self.passages.push(passage);
        }
        self.posted = true;
        self.composer.clear();
        self.note_selection = Selection::default();
        Ok(())
    }

    /// Append a completed local-model assistant reply to the journal and context window.
    pub fn append_assistant_reply(&mut self, reply: &str) -> Result<(), &'static str> {
        let trimmed = reply.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        if self.journal.remaining() <= usize::from(self.proposal.is_some()) {
            return Err("No room in journal for assistant reply");
        }
        let mut end = trimmed.len().min(4096);
        while end > 0 && !trimmed.is_char_boundary(end) {
            end -= 1;
        }
        let text = trimmed[..end].to_owned();
        let cursor = self
            .journal
            .append(
                Participant::Agent(1),
                None,
                Contribution::Message { text, target: None },
            )
            .map_err(|_| "Cannot record assistant reply")?;
        let doc = self.name().to_owned();
        self.window.link(
            EntityRef::Event(cursor),
            EntityRef::Document {
                id: doc,
                revision: self.snapshot().revision(),
            },
            "replies_about",
            Provenance::Explicit,
            None,
        );
        self.posted = true;
        Ok(())
    }

    /// Restore journal, revolving CRDT context window, and anchored passages
    /// from a persisted `ActivityRecord` onto this session's replica.
    pub fn restore_activity(&mut self, record: &ActivityRecord) -> Result<(), &'static str> {
        let journal = record
            .restore_journal()
            .map_err(|_| "Saved journal is invalid")?;
        let snap = self.snapshot();
        let bytes = snap.bytes();
        let mut passages = Vec::with_capacity(record.passages.len());
        for saved in &record.passages {
            let s = snap.snap(saved.start.min(bytes), Bias::Left);
            let e = snap.snap(saved.end.min(bytes), Bias::Right);
            if let (Ok(start), Ok(end)) = (
                self.replica.anchor(s, Bias::Right),
                self.replica.anchor(e.max(s), Bias::Left),
            ) {
                passages.push(Passage {
                    start,
                    end,
                    quote: saved.quote.clone(),
                });
            }
        }
        self.activity_id = record.activity;
        self.journal = journal;
        self.window = record.window.clone();
        self.passages = passages;
        self.posted = self.journal.head() != self.journal.floor();
        Ok(())
    }

    /// Persist this activity's journal, causal context window, and anchored passages to `store`.
    pub fn persist(&self, store: &Store) -> Result<(), &'static str> {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let passages = self
            .passages
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let start = self.replica.resolve(&p.start).ok()?;
                let end = self.replica.resolve(&p.end).ok()?;
                Some(SavedPassage {
                    target: i as u64 + 2,
                    start,
                    end: end.max(start),
                    quote: p.quote.clone(),
                })
            })
            .collect();
        let record = ActivityRecord::from_live(
            self.activity_id,
            self.name(),
            self.source
                .as_ref()
                .map(|s| s.path.to_string_lossy().into_owned()),
            now_ms,
            &self.journal,
            self.window.clone(),
            passages,
        )
        .map_err(|_| "Cannot snapshot activity")?;
        store.save(&record).map_err(|_| "Cannot persist activity")
    }

    pub fn decide(&mut self, accepted: bool) -> Result<(), &'static str> {
        let proposal = self.proposal.as_ref().ok_or("Already reviewed")?;
        let mut next = self.journal.clone();
        next.append(
            Participant::Person(1),
            None,
            Contribution::Review {
                message: self.message.ok_or("No proposal")?,
                accepted,
            },
        )
        .map_err(|_| "No space to record this decision")?;
        if accepted {
            let position = self.target()?;
            self.replica
                .apply(proposal.clone())
                .map_err(|_| "The draft changed. This suggestion has expired.")?;
            self.selection = Selection::at(position);
        }
        self.journal = next;
        self.proposal = None;
        self.decision = Some(accepted);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posts_follow_distinct_ranges_and_recover_after_deletion() -> Result<(), &'static str> {
        let mut s = Session::sample()?;
        s.selection = Selection {
            anchor: 11,
            head: 3,
        };
        s.discuss()?;
        assert!(s.post().is_err());
        assert_eq!(s.location(0), Some(3..11));
        s.composer = "First".into();
        s.post()?;
        s.selection = Selection { anchor: 0, head: 2 };
        s.discuss()?;
        s.composer = "Next".into();
        s.post()?;
        s.edit(11, 11, "!")?;
        s.edit(3, 3, "🐉")?;
        s.edit(0, 0, "//\n")?;
        assert_eq!(
            s.snapshot().read(s.location(2).unwrap()).unwrap(),
            "greeting"
        );
        assert_eq!(s.location(3), Some(3..5));
        s.edit(10, 18, "")?;
        assert!(s.reference(2).unwrap().starts_with("Removed"));
        s.undo(false)?;
        assert_eq!(s.location(2), Some(10..18));
        let targets: Vec<_> = s
            .journal
            .since(s.journal.floor())
            .unwrap()
            .iter()
            .filter_map(|e| match e.content {
                Contribution::Message { target, .. } => target,
                _ => None,
            })
            .collect();
        assert_eq!(targets, [1, 1, 2, 3]);
        Ok(())
    }

    #[test]
    fn multi_line_attachment_survives_internal_edits_and_detach_keeps_the_note() {
        let mut s = Session::sample().unwrap();
        s.selection = Selection {
            anchor: 3,
            head: s.target().unwrap() + 10,
        };
        s.composer = "Unfinished".into();
        s.discuss().unwrap();
        let range = s.location(0).unwrap();
        s.edit(5, 5, "e\u{301}").unwrap();
        assert_eq!(s.location(0).unwrap(), range.start..range.end + 3);
        assert!(s.reference(0).unwrap().contains("greeting"));
        s.detach();
        assert_eq!(s.composer, "Unfinished");
        assert_eq!(s.location(0), None);
    }

    #[test]
    fn stale_acceptance_preserves_both_histories() -> Result<(), &'static str> {
        let mut session = Session::sample()?;
        let target = session.target()?;
        let head = session.journal.head();
        session.edit(0, 0, "// 🐉\n")?;
        assert_eq!(session.target()?, target + "// 🐉\n".len());
        assert!(session.stale());
        assert!(session.decide(true).is_err());
        assert_eq!(session.journal.head(), head);
        assert_eq!(session.snapshot().line(2), Some(BEFORE));
        session.decide(false)?;
        assert!(session.decide(true).is_err());
        Ok(())
    }

    #[test]
    fn pending_review_keeps_the_last_slot_and_preserves_an_unsent_note() -> Result<(), &'static str>
    {
        let mut session = Session::sample()?;
        while session.journal.remaining() > 1 {
            session.composer = "Example".into();
            session.post()?;
        }
        session.composer = "Unsent".into();
        assert!(session.post().is_err());
        assert_eq!(session.composer, "Unsent");
        session.decide(true)?;
        assert_eq!(session.journal.remaining(), 0);
        Ok(())
    }

    #[test]
    fn accepted_edit_is_one_undo_step_and_only_applies_once() -> Result<(), &'static str> {
        let mut session = Session::sample()?;
        session.composer = "Apply this".into();
        session.post()?;
        assert_eq!(session.snapshot().line(1), Some(BEFORE));
        session.decide(true)?;
        assert_eq!(session.snapshot().line(1), AFTER.lines().next());
        assert!(session.decide(true).is_err());
        session.undo(false)?;
        assert_eq!(session.snapshot().line(1), Some(BEFORE));
        Ok(())
    }
}
