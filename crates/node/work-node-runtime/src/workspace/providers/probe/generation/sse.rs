use super::{Budget, Mutex, Output, ProviderApi, Value, json};

const INVALID: &str = "Invalid or incomplete model stream";
#[derive(Default)]
struct Text {
    pending: String,
    input: Option<u64>,
    output: Option<u64>,
    finished: bool,
}
impl Text {
    fn frame(&mut self, line: &str, api: ProviderApi) -> Result<(), &'static str> {
        let Some(data) = line.trim_end().strip_prefix("data:").map(str::trim_start) else {
            return Ok(());
        };
        if data == "[DONE]" {
            self.finished = true;
            return Ok(());
        }
        if data.is_empty() {
            return Ok(());
        }
        let frame: Value = serde_json::from_str(data).map_err(|_| INVALID)?;
        if !frame["error"].is_null()
            || matches!(
                frame["type"].as_str(),
                Some("error" | "response.failed" | "response.incomplete")
            )
        {
            return Err("Provider generation failed");
        }
        let (delta, usage) = match api {
            ProviderApi::OpenaiCompletions => {
                (&frame["choices"][0]["delta"]["content"], &frame["usage"])
            }
            ProviderApi::OpenaiResponses => {
                self.finished = frame["type"] == "response.completed";
                let text = if frame["type"] == "response.output_text.delta" {
                    &frame["delta"]
                } else {
                    &Value::Null
                };
                (text, &frame["response"]["usage"])
            }
            ProviderApi::AnthropicMessages => {
                self.finished = frame["type"] == "message_stop";
                let text = if frame["delta"]["type"] == "text_delta" {
                    &frame["delta"]["text"]
                } else {
                    &Value::Null
                };
                let usage = if frame["type"] == "message_start" {
                    &frame["message"]["usage"]
                } else {
                    &frame["usage"]
                };
                (text, usage)
            }
        };
        if let Some(text) = delta.as_str() {
            self.pending.push_str(text);
        }
        self.input = usage["prompt_tokens"]
            .as_u64()
            .or_else(|| usage["input_tokens"].as_u64())
            .or(self.input);
        self.output = usage["completion_tokens"]
            .as_u64()
            .or_else(|| usage["output_tokens"].as_u64())
            .or(self.output);
        Ok(())
    }
    fn flush(
        &mut self,
        budget: Budget,
        state: &Mutex<Output>,
        secrets: &[String],
    ) -> Result<(), &'static str> {
        let mut value = state.lock().map_err(|_| INVALID)?;
        if !budget.check(self.input.unwrap_or(0), self.output.unwrap_or(0))
            || value.text.len() + self.pending.len() > 64 * 1024
        {
            return Err("Generation budget exceeded");
        }
        if let (Some(input), Some(output)) = (self.input, self.output) {
            value.usage = json!({"inputTokens":input,"outputTokens":output,"costMicros":budget.charge(input,output)});
        }
        // Hold back any suffix that could be the beginning of a configured credential.
        let mut keep = 0;
        for secret in secrets.iter().filter(|s| !s.is_empty()) {
            if self.pending.contains(secret) {
                return Err("Sensitive provider output rejected");
            }
            if !self.finished {
                let possible = secret.len().min(self.pending.len());
                let count = (1..=possible)
                    .rev()
                    .find(|&n| self.pending.as_bytes().ends_with(&secret.as_bytes()[..n]))
                    .unwrap_or(0);
                keep = keep.max(count);
            }
        }
        let end = self.pending.len() - keep;
        value.text.push_str(&self.pending[..end]);
        self.pending.drain(..end);
        if self.finished && value.text.is_empty() {
            return Err(INVALID);
        }
        Ok(())
    }
}

pub(super) async fn consume(
    mut response: reqwest::Response,
    api: ProviderApi,
    budget: Budget,
    state: &Mutex<Output>,
    secrets: &[String],
) -> Result<(), &'static str> {
    let mut text = Text::default();
    let mut buffer = Vec::new();
    let mut total = 0;
    while let Some(chunk) = response.chunk().await.map_err(|_| INVALID)? {
        total += chunk.len();
        if total > 2 * 1024 * 1024 {
            return Err(INVALID);
        }
        buffer.extend_from_slice(&chunk);
        let mut start = 0;
        while let Some(n) = buffer[start..].iter().position(|&b| b == b'\n') {
            text.frame(
                std::str::from_utf8(&buffer[start..start + n]).map_err(|_| INVALID)?,
                api,
            )?;
            start += n + 1;
            if text.finished {
                break;
            }
        }
        buffer.drain(..start);
        text.flush(budget, state, secrets)?;
        if text.finished {
            return Ok(());
        }
    }
    Err(INVALID)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_visible_text_and_metered_usage_are_delivered() {
        let mut text = Text::default();
        text.frame(r#"data: {"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"hidden"}}"#,ProviderApi::AnthropicMessages).unwrap();
        text.frame(
            r#"data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"answer"}}"#,
            ProviderApi::AnthropicMessages,
        )
        .unwrap();
        text.frame(
            r#"data: {"type":"response.output_text.delta","delta":" visible"}"#,
            ProviderApi::OpenaiResponses,
        )
        .unwrap();
        text.frame(r#"data: {"type":"response.completed","response":{"usage":{"input_tokens":2,"output_tokens":5}}}"#,ProviderApi::OpenaiResponses).unwrap();
        assert_eq!(text.pending, "answer visible");
        assert_eq!(text.input, Some(2));
        assert_eq!(text.output, Some(5));
        assert!(text.finished);
    }
    #[test]
    fn secrets_split_between_events_and_price_overruns_are_not_released() {
        let state = Mutex::new(Output {
            text: String::new(),
            done: false,
            error: None,
            usage: Value::Null,
            alive: std::time::Instant::now(),
        });
        let budget = Budget {
            output: 10,
            total: 20,
            cost: Some(12),
            rates: Some((1_000_000, 2_000_000)),
        };
        assert!(budget.check(2, 5));
        assert!(!budget.check(2, 6));
        let mut text = Text {
            pending: "answer abc".into(),
            ..Default::default()
        };
        let secrets = ["abcdef".to_owned()];
        text.flush(budget, &state, &secrets).unwrap();
        text.pending.push_str("def");
        assert!(text.flush(budget, &state, &secrets).is_err());
        assert_eq!(state.lock().unwrap().text, "answer ");
    }
}
