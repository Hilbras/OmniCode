//! Transcript item types shared by the TUI app, projection and rendering.

use crate::markdown::ToolCard;

/// One transcript line.
#[derive(Debug, Clone, PartialEq)]
pub struct TranscriptItem {
    pub kind: TranscriptKind,
    pub text: String,
}

pub use crate::shell_mode::{ShellMsg, ShellRun};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranscriptKind {
    Info,
    Notice,
    Error,
    User,
    /// Assistant answer text.
    Assistant,
    /// Reasoning/thinking block.
    Thinking,
    /// Structured tool-call card.
    Tool(ToolCard),
    /// Subagent spawn/completion card (old subagent cards grouped in the transcript).
    Subagent(SubagentCard),
    /// Background task completion card (spec 0020b).
    Task(crate::task_card::TaskCard),
    /// Cron-fired / missed-reminder transcript card (old `CronMessageComponent`).
    Cron(crate::cron_card::CronCard),
    /// `! shell` command echo (old bash-input).
    ShellInput(String),
    /// Swarm mode marker (`● Swarm activated` etc.).
    SwarmMarker {
        label: String,
        dim: bool,
    },
    /// Skill activation card (old `SkillActivationComponent`).
    SkillActivated {
        name: String,
        args: Option<String>,
    },
    /// `! shell` output.
    ShellOutput {
        stdout: String,
        stderr: String,
        is_error: bool,
    },
    /// Live `Agent Swarm` progress panel (old `AgentSwarmProgressComponent`).
    SwarmPanel(Box<crate::swarm_panel::SwarmProgress>),
    /// Goal status box (old `GoalStatusMessageComponent`).
    GoalPanel(Box<omnicode_sdk::tools::goal::GoalSnapshot>),
    /// `● Goal set` lifecycle marker (old `GoalSetMessageComponent`).
    GoalSet,
    /// Low-profile goal lifecycle marker (old `GoalMarkerComponent`).
    GoalMarker {
        headline: String,
        tone: GoalTone,
    },
    /// Deterministic goal completion card (old `buildGoalCompletionMessage`).
    GoalComplete(String),
    /// Compaction block (old `CompactionComponent`): running, complete or
    /// cancelled, with optional instruction and summary (expanded via Ctrl+O).
    Compaction(CompactionView),
    /// `ExitPlanMode` plan box (old `PlanBoxComponent`).
    PlanBox(Box<crate::plan_box::PlanBox>),
    /// Background-agent lifecycle transcript card (old
    /// `BackgroundAgentStatusComponent`).
    BackgroundAgent(Box<crate::background_agent_card::BackgroundAgentStatus>),
    /// `/status` report panel (old `StatusPanelComponent`).
    Status(Box<crate::status_panel::StatusReport>),
}

/// Lifecycle status of one subagent card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubagentStatus {
    Running,
    Completed,
    Failed,
    Stopped,
}

impl SubagentStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            SubagentStatus::Running => "running",
            SubagentStatus::Completed => "completed",
            SubagentStatus::Failed => "failed",
            SubagentStatus::Stopped => "stopped",
        }
    }
}

pub use crate::subagent_model::SubagentCard;

/// Compaction block state rendered as the old `CompactionComponent`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactionView {
    pub phase: CompactionPhase,
    pub instruction: Option<String>,
    pub summary: Option<String>,
    pub tokens_before: Option<u64>,
    pub tokens_after: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactionPhase {
    Running,
    Complete,
    Cancelled,
}

impl CompactionView {
    pub fn running(instruction: Option<String>) -> Self {
        Self {
            phase: CompactionPhase::Running,
            instruction,
            summary: None,
            tokens_before: None,
            tokens_after: None,
        }
    }

    pub fn complete(
        instruction: Option<String>,
        summary: String,
        tokens_before: u64,
        tokens_after: u64,
    ) -> Self {
        Self {
            phase: CompactionPhase::Complete,
            instruction,
            summary: Some(summary),
            tokens_before: Some(tokens_before),
            tokens_after: Some(tokens_after),
        }
    }

    pub fn cancelled(instruction: Option<String>) -> Self {
        Self {
            phase: CompactionPhase::Cancelled,
            instruction,
            summary: None,
            tokens_before: None,
            tokens_after: None,
        }
    }

    /// Old `hasHiddenContent`: a completed compaction with a summary.
    pub fn has_summary(&self) -> bool {
        self.phase == CompactionPhase::Complete
            && self.summary.as_deref().is_some_and(|s| !s.is_empty())
    }
}

/// Goal marker tone (old `GoalMarkerComponent` accent tokens).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoalTone {
    Warning,
    Primary,
    Success,
    Dim,
}
