//! Usage accounting and budget-matrix unit tests (spec 0023e).

use omnicode_config::{BudgetLimits, ModelPricing, ResolvedBudgetsConfig};
use omnicode_sdk::events::SdkEvent;
use omnicode_sdk::usage::{
    BudgetBreach, SCOPE_AGENT, SCOPE_SESSION, UsageTotals, budget_facts, budget_lines,
    check_budget, turn_budget, turn_usage, usage_for_agent, usage_report, usage_totals,
};
use serde_json::{Value, json};

fn ev(seq: u64, kind: &str, payload: Value) -> SdkEvent {
    SdkEvent {
        seq,
        kind: kind.into(),
        ts: 1_000 + seq as i64,
        session_id: "s1".into(),
        agent_id: "main".into(),
        payload,
        hash: String::new(),
    }
}

fn usage_payload(input: u64, output: u64, cache_read: u64, cache_write: u64) -> Value {
    json!({
        "input_tokens": input,
        "output_tokens": output,
        "cache_read_tokens": cache_read,
        "cache_write_tokens": cache_write,
    })
}

fn ledger() -> Vec<SdkEvent> {
    vec![
        ev(1, "prompt_submitted", json!({"text": "first"})),
        ev(
            2,
            "assistant_message",
            json!({"id": "m-1-1", "text": "a", "usage": usage_payload(100, 20, 50, 10)}),
        ),
        ev(
            3,
            "agent_completed",
            json!({
                "agent_id": "sub-1",
                "usage": usage_payload(30, 5, 0, 0),
            }),
        ),
        ev(
            4,
            "assistant_message",
            json!({"id": "m-1-2", "text": "b", "usage": usage_payload(40, 5, 5, 0)}),
        ),
        ev(5, "prompt_submitted", json!({"text": "second"})),
        ev(
            6,
            "assistant_message",
            json!({"id": "m-2-1", "text": "c", "usage": usage_payload(10, 5, 0, 0)}),
        ),
    ]
}

#[test]
fn usage_accounting_session_turn_agent_cached_and_pricing() {
    let events = ledger();
    let totals = usage_totals(&events);
    assert_eq!(totals.turns, 2);
    assert_eq!(totals.requests, 4, "3 assistant messages + 1 subagent");
    assert_eq!(totals.input_tokens, 180);
    assert_eq!(totals.output_tokens, 35);
    assert_eq!(totals.cache_read_tokens, 55);
    assert_eq!(totals.cache_write_tokens, 10);
    assert_eq!(totals.prompt_tokens(), 245);
    assert_eq!(totals.total_tokens(), 280);

    let main = usage_for_agent(&events, "main");
    assert_eq!(main.turns, 2);
    assert_eq!(main.requests, 3);
    assert_eq!(main.input_tokens, 150);
    assert_eq!(main.output_tokens, 30);
    assert_eq!(main.total_tokens(), 245);

    let child = usage_for_agent(&events, "sub-1");
    assert_eq!(child.turns, 1);
    assert_eq!(child.requests, 1);
    assert_eq!(child.input_tokens, 30);
    assert_eq!(child.output_tokens, 5);
    assert_eq!(child.total_tokens(), 35);

    let first_turn = turn_usage(&events, 1);
    assert_eq!(first_turn.requests, 3);
    assert_eq!(first_turn.total_tokens(), 265);
    let second_turn = turn_usage(&events, 2);
    assert_eq!(second_turn.requests, 1);
    assert_eq!(second_turn.total_tokens(), 15);
    assert!(turn_usage(&events, 0).is_empty());
    assert!(turn_usage(&events, 9).is_empty());

    let pricing = ModelPricing {
        input_per_mtok: 3.0,
        output_per_mtok: 15.0,
        cache_read_per_mtok: 0.3,
        cache_write_per_mtok: 3.75,
    };
    let expected_cost = (180.0 * 3.0 + 35.0 * 15.0 + 55.0 * 0.3 + 10.0 * 3.75) / 1_000_000.0;
    let report = usage_report(&events, Some(&pricing));
    assert_eq!(report.session, totals);
    assert_eq!(report.agents["main"], main);
    assert_eq!(report.agents["sub-1"], child);
    assert_eq!(report.by_turn.len(), 2);
    assert_eq!(report.current_turn, second_turn);
    assert!((report.cost_usd.unwrap() - expected_cost).abs() < 1e-12);
    assert!(usage_report(&events, None).cost_usd.is_none());
    assert!((totals.cost_usd(&pricing) - expected_cost).abs() < 1e-12);
}

#[test]
fn budget_stop_matrix_exact_boundaries_and_ordering() {
    let at = |tokens, turns| UsageTotals {
        input_tokens: tokens,
        turns,
        ..Default::default()
    };
    let token_limits = BudgetLimits {
        max_tokens: Some(100),
        max_turns: None,
        max_wall_clock_ms: None,
    };
    assert_eq!(
        check_budget(SCOPE_SESSION, &token_limits, &at(99, 0), 0, 0),
        None
    );
    assert_eq!(
        check_budget(SCOPE_SESSION, &token_limits, &at(100, 0), 0, 0),
        Some(BudgetBreach {
            scope: "session".into(),
            limit: "tokens".into(),
            used: 100,
            limit_value: 100,
        })
    );
    assert!(check_budget(SCOPE_SESSION, &token_limits, &at(101, 0), 0, 0).is_some());

    let turn_limits = BudgetLimits {
        max_tokens: None,
        max_turns: Some(2),
        max_wall_clock_ms: None,
    };
    assert_eq!(
        check_budget(SCOPE_AGENT, &turn_limits, &at(0, 1), 0, 0),
        None
    );
    assert_eq!(
        check_budget(SCOPE_AGENT, &turn_limits, &at(0, 2), 0, 0).map(|b| (
            b.scope,
            b.limit,
            b.used,
            b.limit_value
        )),
        Some(("agent".into(), "turns".into(), 2, 2))
    );

    let wall_limits = BudgetLimits {
        max_tokens: None,
        max_turns: None,
        max_wall_clock_ms: Some(1_000),
    };
    assert_eq!(
        check_budget(SCOPE_SESSION, &wall_limits, &at(0, 0), 5_000, 5_999),
        None
    );
    assert_eq!(
        check_budget(SCOPE_SESSION, &wall_limits, &at(0, 0), 5_000, 6_000).map(|b| (
            b.limit,
            b.used,
            b.limit_value
        )),
        Some(("wall_clock".into(), 1_000, 1_000))
    );

    // Tokens win ordering over turns and wall clock.
    let all = BudgetLimits {
        max_tokens: Some(1),
        max_turns: Some(1),
        max_wall_clock_ms: Some(1),
    };
    let breach = check_budget(SCOPE_SESSION, &all, &at(1, 1), 0, 5).unwrap();
    assert_eq!(breach.limit, "tokens");
    assert_eq!(
        breach.payload(),
        json!({"scope": "session", "limit": "tokens", "used": 1, "limit_value": 1})
    );
}

#[test]
fn turn_budget_chooses_tightest_session_or_agent_limit() {
    let budgets = ResolvedBudgetsConfig {
        session: BudgetLimits {
            max_tokens: Some(100),
            max_turns: Some(5),
            max_wall_clock_ms: Some(3_600_000),
        },
        agent: BudgetLimits {
            max_tokens: Some(50),
            max_turns: None,
            max_wall_clock_ms: Some(60_000),
        },
        pricing: None,
    };
    // 30 tokens used, 30s elapsed before this turn.
    let events = vec![
        ev(1, "prompt_submitted", json!({"text": "go"})),
        ev(
            2,
            "assistant_message",
            json!({"usage": usage_payload(30, 0, 0, 0)}),
        ),
    ];
    let mut events = events;
    events[0].ts = 1_000;
    let budget = turn_budget(&budgets, &events, 31_000).expect("configured budget");
    // Agent limit is tighter (50-30=20 remaining vs session 100-30=70).
    let tokens = budget.tokens.unwrap();
    assert_eq!(tokens.scope, SCOPE_AGENT);
    assert_eq!(tokens.limit_value, 50);
    assert_eq!(tokens.base, 30);
    // Wall clock: agent limit 60s - 30s elapsed = 30s remaining vs session 3600s.
    let wall = budget.wall_clock_ms.unwrap();
    assert_eq!(wall.scope, SCOPE_AGENT);
    assert_eq!(wall.limit_value, 60_000);
    assert_eq!(wall.base, 30_000);

    // Session limit becomes tighter when its remaining is smaller.
    let session_tight = ResolvedBudgetsConfig {
        session: BudgetLimits {
            max_tokens: Some(40),
            max_turns: None,
            max_wall_clock_ms: Some(40_000),
        },
        ..budgets
    };
    let budget = turn_budget(&session_tight, &events, 31_000).unwrap();
    let tokens = budget.tokens.unwrap();
    assert_eq!(tokens.scope, SCOPE_SESSION);
    assert_eq!(tokens.limit_value, 40);
    assert_eq!(budget.wall_clock_ms.unwrap().scope, SCOPE_SESSION);

    // Unconfigured budgets yield no turn budget.
    assert!(turn_budget(&ResolvedBudgetsConfig::default(), &events, 31_000).is_none());
}

#[test]
fn budget_facts_and_lines_report_used_limit_remaining() {
    let budgets = ResolvedBudgetsConfig {
        session: BudgetLimits {
            max_tokens: Some(1_000),
            max_turns: Some(5),
            max_wall_clock_ms: Some(600_000),
        },
        agent: BudgetLimits::default(),
        pricing: None,
    };
    let events = ledger();
    let facts = budget_facts(&budgets, &events, events[0].ts + 2_000).unwrap();
    assert_eq!(facts["session"]["tokens"]["used"], 280);
    assert_eq!(facts["session"]["tokens"]["limit"], 1_000);
    assert_eq!(facts["session"]["tokens"]["remaining"], 720);
    assert_eq!(facts["session"]["turns"]["used"], 2);
    assert_eq!(facts["session"]["turns"]["remaining"], 3);
    assert_eq!(facts["session"]["wall_clock"]["used"], 2_000);
    assert_eq!(facts["session"]["wall_clock"]["remaining"], 598_000);
    assert!(facts.get("agent").is_none());

    let lines = budget_lines(&budgets, &events, events[0].ts + 2_000);
    assert!(
        lines
            .iter()
            .any(|l| l.contains("session tokens: 280 / 1000 (720 left)")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains("session wall clock: 2s / 600s (598s left)")),
        "{lines:?}"
    );
    assert!(budget_facts(&ResolvedBudgetsConfig::default(), &events, 0).is_none());
    assert!(budget_lines(&ResolvedBudgetsConfig::default(), &events, 0).is_empty());
}

#[test]
fn budgets_config_section_round_trips_through_public_types() {
    let config = omnicode_config::parse_toml(
        r#"
[budgets.session]
max_tokens = 500
[budgets.agent]
max_turns = 3
[budgets.pricing]
input_per_mtok = 2.0
"#,
    )
    .unwrap();
    let resolved = config.budgets.resolve();
    assert_eq!(resolved.session.max_tokens, Some(500));
    assert_eq!(resolved.agent.max_turns, Some(3));
    assert_eq!(resolved.pricing.unwrap().input_per_mtok, 2.0);
    let _totals = UsageTotals::default();
}
