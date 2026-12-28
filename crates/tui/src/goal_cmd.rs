//! `/goal` command parser and live warning (old `parseGoalCommand`,
//! `goalArgumentCompletions`, `goalObjectiveLengthWarning`).

use omnicode_sdk::tools::goal::MAX_GOAL_OBJECTIVE_LENGTH;

/// Parsed `/goal` command (old `ParsedGoalCommand`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedGoalCommand {
    Status,
    Pause,
    Resume,
    Cancel,
    Create {
        objective: String,
        replace: bool,
    },
    NextAdd {
        objective: String,
    },
    NextManage,
    Error {
        message: String,
        hint: bool,
        restore_input: bool,
    },
}

/// Old `parseGoalCommand`.
pub fn parse_goal_command(raw_args: &str) -> ParsedGoalCommand {
    let args = raw_args.trim();
    if args.is_empty() || args == "status" {
        return ParsedGoalCommand::Status;
    }
    let tokens: Vec<&str> = args.split_whitespace().collect();
    if tokens[0] == "next" {
        return parse_next(&tokens);
    }
    if tokens.len() == 1 && matches!(tokens[0], "pause" | "resume" | "cancel") {
        return match tokens[0] {
            "pause" => ParsedGoalCommand::Pause,
            "resume" => ParsedGoalCommand::Resume,
            _ => ParsedGoalCommand::Cancel,
        };
    }
    let mut index = 0usize;
    let mut replace = false;
    if tokens[index] == "replace" {
        replace = true;
        index += 1;
    }
    // `--` ends subcommand parsing so an objective can begin with a reserved word.
    if tokens.get(index) == Some(&"--") {
        index += 1;
    }
    let objective = tokens[index.min(tokens.len())..].join(" ");
    let objective = objective.trim().to_string();
    if objective.is_empty() {
        return ParsedGoalCommand::Error {
            message: "Provide a goal objective, e.g. `/goal Ship feature X`.".to_string(),
            hint: true,
            restore_input: false,
        };
    }
    if objective.chars().count() > MAX_GOAL_OBJECTIVE_LENGTH {
        return ParsedGoalCommand::Error {
            message: format!(
                "Goal objective is too long (max {MAX_GOAL_OBJECTIVE_LENGTH} characters). Put long content in a file and reference the file path."
            ),
            hint: false,
            restore_input: true,
        };
    }
    ParsedGoalCommand::Create { objective, replace }
}

fn parse_next(tokens: &[&str]) -> ParsedGoalCommand {
    if tokens.len() == 2 && tokens[1] == "manage" {
        return ParsedGoalCommand::NextManage;
    }
    let mut index = 1usize;
    if tokens.get(index) == Some(&"--") {
        index += 1;
    }
    let objective = tokens[index.min(tokens.len())..].join(" ");
    let objective = objective.trim().to_string();
    if objective.is_empty() {
        return ParsedGoalCommand::Error {
            message: "Provide an upcoming goal objective, e.g. `/goal next Ship feature X`, or use `/goal next manage`."
                .to_string(),
            hint: true,
            restore_input: false,
        };
    }
    if objective.chars().count() > MAX_GOAL_OBJECTIVE_LENGTH {
        return ParsedGoalCommand::Error {
            message: format!(
                "Goal objective is too long (max {MAX_GOAL_OBJECTIVE_LENGTH} characters). Put long content in a file and reference the file path."
            ),
            hint: false,
            restore_input: true,
        };
    }
    ParsedGoalCommand::NextAdd { objective }
}

/// Old `goalObjectiveLengthWarning`: live warning while typing a `/goal`
/// objective longer than the limit.
pub fn goal_objective_length_warning(text: &str) -> Option<String> {
    let trimmed = text.trim_start();
    let rest = trimmed.strip_prefix("/goal")?;
    if !rest.is_empty() && !rest.starts_with(' ') {
        return None;
    }
    let parsed = parse_goal_command(rest.trim_start());
    match parsed {
        ParsedGoalCommand::Error {
            restore_input: true,
            ..
        } => Some(
            "Goal objective is too long; put long content in a file and reference the file path."
                .to_string(),
        ),
        ParsedGoalCommand::Create { objective, .. } | ParsedGoalCommand::NextAdd { objective } => {
            if objective.chars().count() > MAX_GOAL_OBJECTIVE_LENGTH {
                Some(format!(
                    "Goal objective is too long ({}/{MAX_GOAL_OBJECTIVE_LENGTH} characters); put long content in a file and reference the file path.",
                    objective.chars().count()
                ))
            } else {
                None
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_status_are_status() {
        assert_eq!(parse_goal_command(""), ParsedGoalCommand::Status);
        assert_eq!(parse_goal_command("status"), ParsedGoalCommand::Status);
    }

    #[test]
    fn control_subcommands() {
        assert_eq!(parse_goal_command("pause"), ParsedGoalCommand::Pause);
        assert_eq!(parse_goal_command("resume"), ParsedGoalCommand::Resume);
        assert_eq!(parse_goal_command("cancel"), ParsedGoalCommand::Cancel);
        // `clear` is an objective, not a subcommand.
        assert_eq!(
            parse_goal_command("clear"),
            ParsedGoalCommand::Create {
                objective: "clear".into(),
                replace: false
            }
        );
    }

    #[test]
    fn plain_and_replace_and_escape() {
        assert_eq!(
            parse_goal_command("Ship feature X"),
            ParsedGoalCommand::Create {
                objective: "Ship feature X".into(),
                replace: false
            }
        );
        assert_eq!(
            parse_goal_command("replace Ship feature Y"),
            ParsedGoalCommand::Create {
                objective: "Ship feature Y".into(),
                replace: true
            }
        );
        assert_eq!(
            parse_goal_command("-- --leading-option is part of the goal"),
            ParsedGoalCommand::Create {
                objective: "--leading-option is part of the goal".into(),
                replace: false
            }
        );
        assert_eq!(
            parse_goal_command("--retry-strategy Ship feature X"),
            ParsedGoalCommand::Create {
                objective: "--retry-strategy Ship feature X".into(),
                replace: false
            }
        );
    }

    #[test]
    fn next_commands_and_hint() {
        assert_eq!(
            parse_goal_command("next Ship release notes"),
            ParsedGoalCommand::NextAdd {
                objective: "Ship release notes".into()
            }
        );
        assert_eq!(
            parse_goal_command("next manage"),
            ParsedGoalCommand::NextManage
        );
        assert_eq!(
            parse_goal_command("next -- manage release notes"),
            ParsedGoalCommand::NextAdd {
                objective: "manage release notes".into()
            }
        );
        assert_eq!(
            parse_goal_command("next"),
            ParsedGoalCommand::Error {
                message: "Provide an upcoming goal objective, e.g. `/goal next Ship feature X`, or use `/goal next manage`."
                    .into(),
                hint: true,
                restore_input: false
            }
        );
    }

    #[test]
    fn over_limit_objective_rejected_with_restore() {
        let args = "x".repeat(4001);
        let parsed = parse_goal_command(&args);
        match parsed {
            ParsedGoalCommand::Error {
                message,
                hint,
                restore_input,
            } => {
                assert!(message.contains("max 4000 characters"));
                assert!(!hint);
                assert!(restore_input);
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(matches!(
            parse_goal_command(&format!("next {args}")),
            ParsedGoalCommand::Error {
                restore_input: true,
                ..
            }
        ));
    }

    #[test]
    fn length_warning_rules() {
        let long = "x".repeat(4001);
        assert!(goal_objective_length_warning(&format!("/goal {long}")).is_some());
        assert!(goal_objective_length_warning(&format!("  /goal {long}")).is_some());
        assert!(goal_objective_length_warning(&format!("/goal next {long}")).is_some());
        assert!(goal_objective_length_warning(&format!("/goal replace {long}")).is_some());
        assert!(goal_objective_length_warning(&format!("/goal -- {long}")).is_some());
        assert!(goal_objective_length_warning(&format!("/goal {}", "x".repeat(4000))).is_none());
        assert!(goal_objective_length_warning("/goal Ship feature X").is_none());
        assert!(goal_objective_length_warning("/goal").is_none());
        assert!(goal_objective_length_warning("/goal pause").is_none());
        assert!(goal_objective_length_warning("/goal next manage").is_none());
        assert!(goal_objective_length_warning(&format!("/goalie {long}")).is_none());
        assert!(goal_objective_length_warning(&format!("/goal\n{long}")).is_none());
        assert!(goal_objective_length_warning(&format!("/goal\t{long}")).is_none());
    }
}
