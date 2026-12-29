//! Waiting, running, and stopped agent counts for the expanded sidebar.

use std::collections::HashMap;

use ratatui::{
    buffer::Buffer,
    style::{Color, Modifier, Style},
};

use super::render::{display_width, put_segment};
use super::status_color;
use crate::api::schema::AgentStatus;
use crate::app::state::Palette;
use crate::protocol::{ClientShellSnapshot, ClientShellWorkspace};

/// Columns kept for the row's own content before lower-priority counts are dropped.
const MIN_CONTENT_WIDTH: u16 = 8;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct AgentCounts {
    /// Blocked agents: they need the user before they can continue.
    pub(super) waiting: usize,
    pub(super) running: usize,
    /// Agents that finished or are idle.
    pub(super) stopped: usize,
}

impl AgentCounts {
    fn record(&mut self, status: AgentStatus) {
        match status {
            AgentStatus::Blocked => self.waiting += 1,
            AgentStatus::Working => self.running += 1,
            AgentStatus::Done | AgentStatus::Idle => self.stopped += 1,
            AgentStatus::Unknown => {}
        }
    }

    fn add(&mut self, other: Self) {
        self.waiting += other.waiting;
        self.running += other.running;
        self.stopped += other.stopped;
    }

    pub(super) fn total<'a>(snapshots: impl IntoIterator<Item = &'a ClientShellSnapshot>) -> Self {
        let mut counts = Self::default();
        for agent in snapshots.into_iter().flat_map(|snapshot| &snapshot.agents) {
            counts.record(agent.agent_status);
        }
        counts
    }

    /// Non-zero counts, most urgent first.
    fn segments(self, palette: &Palette) -> Vec<(&'static str, usize, Color)> {
        [
            (
                "×",
                self.waiting,
                status_color(AgentStatus::Blocked, palette),
            ),
            (
                "◐",
                self.running,
                status_color(AgentStatus::Working, palette),
            ),
            ("○", self.stopped, palette.overlay1),
        ]
        .into_iter()
        .filter(|(_, count, _)| *count > 0)
        .collect()
    }

    /// Draws the counts right-aligned between `x` and `right`, dropping the least urgent ones
    /// when space is short. Returns the right edge left for the content before them.
    pub(super) fn render(
        self,
        buffer: &mut Buffer,
        x: u16,
        y: u16,
        right: u16,
        symbols: bool,
        palette: &Palette,
    ) -> u16 {
        let mut segments = self
            .segments(palette)
            .into_iter()
            .map(|(symbol, count, color)| {
                let symbol = if symbols { symbol } else { "" };
                (format!("{symbol}{count}"), color)
            })
            .collect::<Vec<_>>();
        let available = right.saturating_sub(x);
        while !segments.is_empty() {
            // Every count is preceded by one separating column.
            let width = segments
                .iter()
                .map(|(text, _)| display_width(text).saturating_add(1))
                .fold(0, u16::saturating_add);
            if width.saturating_add(MIN_CONTENT_WIDTH) <= available {
                let content_right = right - width;
                let mut segment_x = content_right;
                for (text, color) in &segments {
                    segment_x = put_segment(
                        buffer,
                        segment_x.saturating_add(1),
                        y,
                        right,
                        text,
                        Style::default().fg(*color).add_modifier(Modifier::BOLD),
                    );
                }
                return content_right;
            }
            segments.pop();
        }
        right
    }
}

/// Counts per workspace id. Built once per render so rows do not rescan every agent.
pub(super) fn counts_by_workspace(snapshot: &ClientShellSnapshot) -> HashMap<&str, AgentCounts> {
    let mut counts = HashMap::<&str, AgentCounts>::new();
    for agent in &snapshot.agents {
        counts
            .entry(agent.workspace_id.as_str())
            .or_default()
            .record(agent.agent_status);
    }
    counts
}

/// Counts for one row. A repo's main checkout also includes its linked worktrees.
pub(super) fn workspace_counts(
    snapshot: &ClientShellSnapshot,
    workspace: &ClientShellWorkspace,
    by_workspace: &HashMap<&str, AgentCounts>,
) -> AgentCounts {
    let counts_for = |workspace: &ClientShellWorkspace| {
        by_workspace
            .get(workspace.workspace_id.as_str())
            .copied()
            .unwrap_or_default()
    };
    let mut counts = counts_for(workspace);
    if let Some(parent) = workspace
        .worktree
        .as_ref()
        .filter(|worktree| !worktree.is_linked_worktree)
    {
        for linked in snapshot.workspaces.iter().filter(|candidate| {
            candidate
                .worktree
                .as_ref()
                .is_some_and(|member| member.is_linked_worktree && member.key == parent.key)
        }) {
            counts.add(counts_for(linked));
        }
    }
    counts
}
