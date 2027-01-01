//! Local node workflow protocol. Archive and project identities never come from a panel.
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Read only this archive's workflow records in the bound local project.
pub const LIST: &str = "desktop.workflow.list";
/// Create a manually advanced workflow with an idempotency key.
pub const CREATE: &str = "desktop.workflow.create";
/// Execute one calculation or continue to the next review boundary.
pub const ADVANCE: &str = "desktop.workflow.advance";
/// Confirm exactly one pending review, never a tool or model request.
pub const CONFIRM: &str = "desktop.workflow.confirm";
/// Stop an incomplete run without replaying any step.
pub const CANCEL: &str = "desktop.workflow.cancel";
/// Remove a terminal run after independent confirmation.
pub const REMOVE: &str = "desktop.workflow.remove";
/// Each permission is independent. Older hosts reject these actions.
pub const OPERATIONS: &[&str] = &[LIST, CREATE, ADVANCE, CONFIRM, CANCEL, REMOVE];
/// Bounded for the 64 KiB desktop reply and atomic local storage.
pub const MAX_STEPS: usize = 16;
/// Maximum number of live and terminal checkpoints per local binding.
pub const MAX_RUNS: usize = 12;
/// Stable refusal for unsupported operations or malformed arguments.
pub const INVALID: &str = "workflow_invalid";

/// An acyclic numeric program. All inputs refer to earlier zero-based results.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub enum Step {
    /// A non-secret signed integer constant.
    Value { value: i32 },
    /// Checked addition.
    Add { left: u8, right: u8 },
    /// Checked multiplication.
    Multiply { left: u8, right: u8 },
    /// Select an earlier result when the condition is nonzero.
    Choose { condition: u8, yes: u8, no: u8 },
    /// Return one for a strict greater-than comparison and zero otherwise.
    Greater { left: u8, right: u8 },
    /// Wait for explicit confirmation of one result.
    Review { source: u8 },
}

/// Immutable workflow version and client-generated run ID. Use 32 lowercase hex digits.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Plan {
    /// Independent run key, also used to reconcile a lost creation reply.
    pub run: String,
    /// Caller-defined nonzero version of this recipe.
    pub version: u16,
    /// Every dependency must precede the step consuming it.
    pub steps: Vec<Step>,
}

/// Match the node's active revision. A stale view cannot mutate a newer checkpoint.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Expected {
    /// Previously issued run key.
    pub run: String,
    /// Version of the run, independent of the recipe version.
    pub revision: u32,
    /// Node-issued instance ID. A recreated run never accepts its predecessor’s request.
    pub instance: String,
}

/// Select the number of steps without crossing a review boundary.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Advance {
    /// Run identifier.
    pub run: String,
    /// Expected checkpoint version.
    pub revision: u32,
    /// Node-issued instance ID. A recreated run never accepts its predecessor’s request.
    pub instance: String,
    /// Execute only one step if true.
    pub single: bool,
}

/// A decision is valid only for the exact displayed result and checkpoint.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    /// Previously read checkpoint.
    pub expected: Expected,
    /// The observed numeric result to confirm.
    pub value: i32,
}

/// An operation selected by the granted host capability, never by payload text.
#[derive(Debug, Clone)]
pub enum Request {
    /// Read the current partition.
    List,
    /// Create a pending run without executing its first step.
    Create(Plan),
    /// Process deterministic steps, checkpointing after each.
    Advance(Advance),
    /// Record a human decision on a review step.
    Confirm(Decision),
    /// Cancel the selected run.
    Cancel(Expected),
    /// Clear the selected terminal record.
    Remove(Expected),
}

impl Request {
    /// Decode the closed wire shape before showing the host review.
    /// # Errors
    /// Rejects undeclared fields, unknown actions and mismatched argument types.
    pub fn parse(capability: &str, args: Value) -> Result<Self, &'static str> {
        if !args.is_object() {
            return Err(INVALID);
        }
        let request = match capability {
            LIST if args.as_object().is_some_and(serde_json::Map::is_empty) => Ok(Self::List),
            CREATE => serde_json::from_value(args)
                .map(Self::Create)
                .map_err(|_| INVALID),
            ADVANCE => serde_json::from_value(args)
                .map(Self::Advance)
                .map_err(|_| INVALID),
            CONFIRM => serde_json::from_value(args)
                .map(Self::Confirm)
                .map_err(|_| INVALID),
            CANCEL => serde_json::from_value(args)
                .map(Self::Cancel)
                .map_err(|_| INVALID),
            REMOVE => serde_json::from_value(args)
                .map(Self::Remove)
                .map_err(|_| INVALID),
            _ => Err(INVALID),
        }?;
        let valid = |id: &str| {
            id.len() == 32
                && id
                    .bytes()
                    .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
        };
        let expected = |e: &Expected| valid(&e.run) && valid(&e.instance) && e.revision > 0;
        let ok = match &request {
            Self::List => true,
            Self::Create(p) => {
                valid(&p.run) && p.version != 0 && (1..=MAX_STEPS).contains(&p.steps.len())
            }
            Self::Advance(a) => valid(&a.run) && valid(&a.instance) && a.revision > 0,
            Self::Confirm(d) => expected(&d.expected),
            Self::Cancel(e) | Self::Remove(e) => expected(e),
        };
        ok.then_some(request).ok_or(INVALID)
    }
    /// Canonical permission, rechecked against the admission at dispatch.
    #[must_use]
    pub fn capability(&self) -> &'static str {
        match self {
            Self::List => LIST,
            Self::Create(_) => CREATE,
            Self::Advance(_) => ADVANCE,
            Self::Confirm(_) => CONFIRM,
            Self::Cancel(_) => CANCEL,
            Self::Remove(_) => REMOVE,
        }
    }
}
