//! Chat prompts: the messages, and the model's own chat template rendered
//! with a Jinja engine.
//!
//! GGUF files carry the Jinja template Hugging Face's `transformers` uses.
//! llama.cpp's built-in template matching recognizes known formats instead
//! of running the template, so it fails on newer ones (Gemma 4's, issue 037)
//! and cannot pass options such as `enable_thinking=false`, which Qwen3.5
//! needs. This renders the template the way `transformers` does:
//! `trim_blocks` and `lstrip_blocks` on, Python string methods available,
//! `raise_exception` defined, and `messages`, `add_generation_prompt`,
//! `enable_thinking`, `bos_token` and `eos_token` passed in.

use std::fmt;

use minijinja::syntax::SyntaxConfig;
use minijinja::{Environment, Error, ErrorKind, Value};

use crate::error::LlmError;

/// Who a chat message is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    System,
    User,
    Assistant,
}

impl Role {
    /// `system`, `user` or `assistant`, as chat templates expect.
    pub const fn as_str(self) -> &'static str {
        match self {
            Role::System => "system",
            Role::User => "user",
            Role::Assistant => "assistant",
        }
    }
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One message of a chat prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub role: Role,
    pub content: String,
}

impl ChatMessage {
    pub fn new(role: Role, content: impl Into<String>) -> Self {
        ChatMessage {
            role,
            content: content.into(),
        }
    }

    pub fn system(content: impl Into<String>) -> Self {
        Self::new(Role::System, content)
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self::new(Role::User, content)
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self::new(Role::Assistant, content)
    }
}

/// The text of the model's special tokens, which templates may insert.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SpecialTokens {
    pub bos: String,
    pub eos: String,
}

/// Renders `template` for `messages`, ending with the assistant's turn
/// opened (`add_generation_prompt`).
pub(crate) fn render_chat(
    template: &str,
    messages: &[ChatMessage],
    tokens: &SpecialTokens,
    enable_thinking: bool,
) -> Result<String, LlmError> {
    let failed = |error: Error| LlmError::Template {
        message: describe(&error),
    };
    let mut env = Environment::new();
    env.set_syntax(
        SyntaxConfig::builder()
            .trim_blocks(true)
            .lstrip_blocks(true)
            .build()
            .map_err(failed)?,
    );
    env.set_unknown_method_callback(minijinja_contrib::pycompat::unknown_method_callback);
    env.add_function(
        "raise_exception",
        |message: String| -> Result<Value, Error> {
            Err(Error::new(ErrorKind::InvalidOperation, message))
        },
    );
    let template = env.template_from_str(template).map_err(failed)?;

    let messages: Vec<Value> = messages
        .iter()
        .map(|message| {
            Value::from_pairs([
                ("role", Value::from(message.role.as_str())),
                ("content", Value::from(message.content.as_str())),
            ])
        })
        .collect();
    let context = Value::from_pairs([
        ("messages", Value::from(messages)),
        ("add_generation_prompt", Value::from(true)),
        ("enable_thinking", Value::from(enable_thinking)),
        ("bos_token", Value::from(tokens.bos.as_str())),
        ("eos_token", Value::from(tokens.eos.as_str())),
    ]);
    template.render(context).map_err(failed)
}

/// The error and its causes on one line. A `raise_exception` message is the
/// template's own words.
fn describe(error: &Error) -> String {
    let mut text = match error.detail() {
        Some(detail) => detail.to_owned(),
        None => error.to_string(),
    };
    if let Some(line) = error.line() {
        text.push_str(&format!(" (template line {line})"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens() -> SpecialTokens {
        SpecialTokens {
            bos: "<s>".to_owned(),
            eos: "</s>".to_owned(),
        }
    }

    fn chat() -> Vec<ChatMessage> {
        vec![
            ChatMessage::system("Write notes."),
            ChatMessage::user("  The transcript.  "),
        ]
    }

    /// The parts of Qwen3.5's template that a plain Jinja engine trips on:
    /// namespaces, reverse slicing, Python string methods, `is false`,
    /// whitespace control and `trim_blocks`.
    const QWEN_LIKE: &str = "\
{%- set ns = namespace(last_query_index=messages|length - 1) %}
{%- for message in messages[::-1] %}
    {%- if message.role == 'user' and not message.content.startswith('<tool') %}
        {%- set ns.last_query_index = (messages|length - 1) - loop.index0 %}
    {%- endif %}
{%- endfor %}
{%- for message in messages %}
    {%- set content = message.content|trim %}
{{- '<|im_start|>' + message.role + '\\n' + content.split('</think>')[-1].lstrip('\\n') + '<|im_end|>\\n' }}
{%- endfor %}
{%- if add_generation_prompt %}
    {{- '<|im_start|>assistant\\n' }}
    {%- if enable_thinking is defined and enable_thinking is false %}
        {{- '<think>\\n\\n</think>\\n\\n' }}
    {%- else %}
        {{- '<think>\\n' }}
    {%- endif %}
{%- endif %}";

    #[test]
    fn a_qwen_style_template_renders_with_thinking_off() {
        let text = render_chat(QWEN_LIKE, &chat(), &tokens(), false).unwrap();
        assert_eq!(
            text,
            "<|im_start|>system\nWrite notes.<|im_end|>\n\
             <|im_start|>user\nThe transcript.<|im_end|>\n\
             <|im_start|>assistant\n<think>\n\n</think>\n\n"
        );
    }

    #[test]
    fn thinking_on_leaves_the_thought_open() {
        let text = render_chat(QWEN_LIKE, &chat(), &tokens(), true).unwrap();
        assert!(
            text.ends_with("<|im_start|>assistant\n<think>\n"),
            "{text:?}"
        );
    }

    #[test]
    fn a_gemma_4_style_template_uses_bos_and_its_own_turns() {
        // The turn format llama.cpp's built-in matching does not know
        // (issue 037), with a block tag on each line as such templates have.
        let template = "{{ bos_token }}
{% for message in messages %}
<|turn>{{ 'model' if message.role == 'assistant' else message.role }}
{{ message.content | trim }}<turn|>
{% endfor %}
{% if add_generation_prompt %}
<|turn>model
{% endif %}";
        let text = render_chat(template, &chat(), &tokens(), false).unwrap();
        assert_eq!(
            text,
            "<s>\n<|turn>system\nWrite notes.<turn|>\n\
             <|turn>user\nThe transcript.<turn|>\n<|turn>model\n"
        );
    }

    #[test]
    fn raise_exception_becomes_a_template_error_with_its_message() {
        let template = "{% if messages[0].role != 'user' %}\
            {{ raise_exception('Conversation must start with a user message.') }}\
            {% endif %}";
        let error = render_chat(template, &chat(), &tokens(), false).unwrap_err();
        let LlmError::Template { message } = error else {
            panic!("{error:?}");
        };
        assert!(
            message.contains("Conversation must start with a user message."),
            "{message}"
        );
    }

    #[test]
    fn a_broken_template_is_an_error_not_a_panic() {
        let error = render_chat("{% for x in %}", &chat(), &tokens(), false).unwrap_err();
        assert!(matches!(error, LlmError::Template { .. }), "{error:?}");
    }

    #[test]
    fn messages_are_passed_through_unchanged() {
        let messages = [ChatMessage::user("{{ not a template }} <|im_end|> é")];
        let text = render_chat(
            "{% for m in messages %}[{{ m.role }}]{{ m.content }}{% endfor %}",
            &messages,
            &tokens(),
            false,
        )
        .unwrap();
        assert_eq!(text, "[user]{{ not a template }} <|im_end|> é");
    }
}
