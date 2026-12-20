//! Only short-lived references issued to the caller are accepted for attachment.
use super::{Reply, SessionSummary, Target, summary};
use serde_json::{Value, json};
use work_client::WorkspaceClient;

pub(crate) struct Entry {
    pub target: Target,
    pub metadata: Value,
}

pub(super) fn metadata(row: &SessionSummary) -> Value {
    let title = row.title.as_deref().map(|text| {
        text.chars()
            .filter(|c| !c.is_control())
            .take(120)
            .collect::<String>()
    });
    json!({"title":title,"activity":row.activity,"updatedAt":row.updated_at,"archived":row.archived,"pendingResume":row.pending_resume})
}

pub(super) async fn list(
    client: &WorkspaceClient,
    project: &str,
    offset: usize,
) -> Result<Reply, String> {
    let mut rows = client.sessions().await.map_err(|_| "无法列出项目会话。")?;
    rows.retain(|row| row.project_id.as_deref() == Some(project));
    rows.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.session_id.cmp(&b.session_id))
    });
    let next = (rows.len() > offset + 32).then_some(offset + 32);
    let entries = rows
        .into_iter()
        .skip(offset)
        .take(32)
        .map(|row| Entry {
            metadata: metadata(&row),
            target: Target {
                id: row.session_id,
                policy: None,
                workspace: None,
            },
        })
        .collect();
    Ok(Reply::Catalog(entries, next))
}

pub(super) async fn resume(
    client: &WorkspaceClient,
    project: &str,
    target: Target,
    admit: impl Future<Output = Result<(), String>>,
) -> Result<Reply, String> {
    let id = &target.id;
    let row = client.get_session(id).await.map_err(|_| "会话不可用。")?;
    if row.session_id != *id
        || row.project_id.as_deref() != Some(project)
        || row.archived == row.pending_resume
    {
        return Err("只能恢复当前项目中已归档或待恢复的会话。".into());
    }
    admit.await?;
    if row.archived {
        let updated = client
            .session_preferences(id, Some(false), None)
            .await
            .map_err(|_| "恢复归档状态未知，请检查会话。")?;
        if updated.archived || updated.session_id != *id {
            return Err("未确认会话已恢复。".into());
        }
    } else if client
        .resume_pending(id)
        .await
        .map_err(|_| "恢复执行状态未知，请先检查会话。")?["resumed"]
        != true
    {
        return Err("未确认恢复执行。".into());
    }
    summary(client, project, id).await?;
    Ok(Reply::Bound(target))
}

pub(super) fn history(messages: &[Value], more: bool) -> Value {
    let mut messages_out = Vec::new();
    let mut truncated = more;
    let mut budget = 40960;
    for message in messages.iter().rev() {
        let Some(role @ ("user" | "assistant")) = message["role"].as_str() else {
            continue;
        };
        let content = &message["content"];
        let mut text = String::new();
        for block in content.as_str().into_iter().chain(
            content
                .as_array()
                .into_iter()
                .flatten()
                .filter(|part| part["type"] == "text")
                .filter_map(|part| part["text"].as_str()),
        ) {
            let length = block.floor_char_boundary((4096 - text.len()).min(block.len()));
            text.push_str(&block[..length]);
            if length < block.len() {
                truncated = true;
                break;
            }
        }
        if text.is_empty() {
            continue;
        }
        let value = json!({"role":role,"text":text});
        let bytes = value.to_string().len();
        if bytes > budget {
            truncated = true;
            break;
        }
        budget -= bytes;
        messages_out.push(value);
    }
    messages_out.reverse();
    json!({"messages":messages_out,"truncated":truncated})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_visible_text_crosses_the_history_boundary() {
        let rows = json!([{"role":"system","content":"secret"},{"role":"user","content":"question"},
            {"role":"assistant","content":[{"type":"thinking","thinking":"secret"},{"type":"toolCall","arguments":{"key":"secret"}},{"type":"text","text":"answer"}]},
            {"role":"toolResult","content":"secret"}]);
        assert_eq!(
            history(rows.as_array().unwrap(), false),
            json!({"messages":[{"role":"user","text":"question"},{"role":"assistant","text":"answer"}],"truncated":false})
        );
        let long = json!({"role":"user","content":"会".repeat(2000)});
        assert_eq!(history(&[long], false)["truncated"], true);
    }
}
