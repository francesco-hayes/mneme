//! A token estimate without a tokenizer.
//!
//! Issue 037 measured a 36-minute transcript of about 7,700 words at 16,459
//! tokens (Ministral's tokenizer) and 16,915 (Qwen3.5's): about 2.2 tokens
//! per word, because the `[hh:mm:ss] Me:` prefix on every line costs about
//! as much as the words. The estimate is the larger of two counts:
//!
//! - **by words**: 2.4 tokens per whitespace-separated word, about 9% over
//!   the measured rate. The prefix's pieces count as words here, so if the
//!   7,700 counted only the spoken words the estimate is higher still.
//! - **by characters**: one token per non-ASCII character and one per three
//!   ASCII characters, a floor for text with few spaces (languages written
//!   without them, long URLs).
//!
//! It errs high on purpose: an estimate that is too low overflows the
//! context, one that is too high only splits a meeting a little sooner.
//! Ordinary prose (notes, the prompt's own instructions, section drafts)
//! costs about 1.3 tokens a word, so for prose it is nearly twice the real
//! count; see [`DRAFT_ESTIMATE_FACTOR`].
//!
//! The estimate of a text is never more than the sum of the estimates of its
//! pieces, so summing line estimates is safe.

use crate::model::ChatMessage;

/// Tokens for a chat message's role markers in the model's chat template.
pub const MESSAGE_OVERHEAD_TOKENS: usize = 8;

/// How much higher the estimate of a model's prose output is than its real
/// length in tokens, at most: 2.4 estimated per word against at least about
/// 1.2 real. Used to budget for section drafts in the merge pass.
pub const DRAFT_ESTIMATE_FACTOR: usize = 2;

/// Estimated tokens in `text` (see the module docs).
pub fn estimate_tokens(text: &str) -> usize {
    let words = text.split_whitespace().count();
    let by_words = (words * 12).div_ceil(5);
    let ascii = text.bytes().filter(u8::is_ascii).count();
    let other = text.chars().filter(|c| !c.is_ascii()).count();
    let by_chars = other + ascii.div_ceil(3);
    by_words.max(by_chars)
}

/// Estimated tokens for a whole chat prompt.
pub fn estimate_messages(messages: &[ChatMessage]) -> usize {
    messages
        .iter()
        .map(|m| MESSAGE_OVERHEAD_TOKENS + estimate_tokens(&m.content))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcript_lines_are_estimated_above_the_rate_measured_in_037() {
        // A typical line: 11 whitespace words with its prefix.
        let line = "[00:12:34] Them: So the plan is to ship it on Friday.";
        assert_eq!(estimate_tokens(line), 27);
        // 7,700 words at 2.4 is 18,480: above both measured counts.
        let words = vec!["word"; 7_700].join(" ");
        let estimate = estimate_tokens(&words);
        assert_eq!(estimate, 18_480);
        assert!(estimate > 16_915);
    }

    #[test]
    fn text_without_spaces_is_counted_by_characters() {
        assert_eq!(estimate_tokens("会議は金曜日に延期"), 9);
        assert_eq!(estimate_tokens(&"a".repeat(300)), 100);
        assert_eq!(estimate_tokens(""), 0);
    }

    #[test]
    fn the_estimate_of_a_whole_is_at_most_the_sum_of_its_lines() {
        let lines = [
            "[00:00:01] Me: Hello there, everyone.",
            "[00:00:04] Them: 会議は金曜日",
            "[00:00:09] Me: https://example.com/a/very/long/path/without/spaces",
        ];
        let whole = lines.join("\n");
        let sum: usize = lines.iter().map(|l| estimate_tokens(l) + 1).sum();
        assert!(estimate_tokens(&whole) <= sum);
    }
}
