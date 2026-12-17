//! Masks the tokens in a text, for the CLI output and the MCP answers.

use serde_json::Value;

/// The characters of a token that stay visible.
const VISIBLE_CHARACTERS: usize = 4;

/// Masks each token in the text, as `ServerTokens::maskIn`: a run of 32 or more ASCII letters and
/// digits with at least one digit keeps its first 4 characters, and each other character becomes
/// a dot.
pub fn mask_in(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut run = String::new();

    let flush = |run: &mut String, output: &mut String| {
        if run.len() >= 32 && run.bytes().any(|byte| byte.is_ascii_digit()) {
            output.push_str(&run[..VISIBLE_CHARACTERS]);
            output.extend(std::iter::repeat_n('•', run.len() - VISIBLE_CHARACTERS));
        } else {
            output.push_str(run);
        }
        run.clear();
    };

    for character in text.chars() {
        if character.is_ascii_alphanumeric() {
            run.push(character);
        } else {
            flush(&mut run, &mut output);
            output.push(character);
        }
    }
    flush(&mut run, &mut output);

    output
}

/// Masks each token in each string of the value, at each level.
pub fn mask_tokens_in(value: &mut Value) {
    match value {
        Value::String(text) => *text = mask_in(text),
        Value::Array(items) => items.iter_mut().for_each(mask_tokens_in),
        Value::Object(map) => map.values_mut().for_each(mask_tokens_in),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::mask_in;

    #[test]
    fn a_token_keeps_its_first_four_characters() {
        let token = "abcd1234abcd1234abcd1234abcd1234";

        assert_eq!(
            mask_in(&format!("key {token}.")),
            format!("key abcd{}.", "•".repeat(28))
        );
        assert_eq!(
            mask_in("abcdefghabcdefghabcdefghabcdefghij"),
            "abcdefghabcdefghabcdefghabcdefghij"
        );
        assert_eq!(mask_in("short1"), "short1");
    }
}
