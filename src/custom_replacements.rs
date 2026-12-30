use crate::{Epub2AudiobookError, compile_regex};
use std::fs;

fn process_line(text: &str) -> (String, String) {
    if text.is_empty() || text.starts_with('#') {
        return (String::new(), String::new());
    }
    text.split_once("==").map_or_else(
        || {
            println!(
                "Custom Replacements File Syntax error - Ignoring line, no '==' found: {text}"
            );
            (String::new(), String::new())
        },
        |(x, y)| (x.to_string(), y.to_string()),
    )
}

fn process_file_text(text: &str) -> Vec<(String, String)> {
    text.lines().map(process_line).collect()
}

/// Applies user-provided regular expression replacements to text.
///
/// # Errors
/// Returns an error if a replacement regular expression fails to compile.
pub fn process_user_replacements(
    text: &str,
    replacements: &[(String, String)],
) -> Result<String, Epub2AudiobookError> {
    let mut ret = text.to_string();

    for replace in replacements {
        let re = compile_regex(&replace.0)?;
        ret = re.replace_all(&ret, &replace.1).to_string();
    }
    Ok(ret)
}

pub fn load_custom_replacements(filename: &str) -> Option<Vec<(String, String)>> {
    let file_result = fs::read_to_string(filename);
    match file_result {
        Ok(file_text) => {
            println!("Opening custom user replacements: {filename}");
            Some(process_file_text(&file_text))
        }
        Err(error) => {
            eprintln!("Unable to open file: {error} {filename}");
            None
        }
    }
}

#[test]
fn test_split_valid_replacement() {
    let text = "word==WORD";
    assert_eq!(process_line(text), ("word".to_string(), "WORD".to_string()));
}

#[test]
fn test_return_empty_for_empty_string() {
    let text = "";
    assert_eq!(process_line(text), (String::new(), String::new()));
}

#[test]
fn test_return_empty_for_missing_splitter() {
    let text = "word  WORD";
    assert_eq!(process_line(text), (String::new(), String::new()));
}

#[test]
fn test_process_line_is_comment() {
    let text = "# comment";
    assert_eq!(process_line(text), (String::new(), String::new()));

    let text = "      # comment";
    assert_eq!(process_line(text), (String::new(), String::new()));

    let text = "# WORD==word";
    assert_eq!(process_line(text), (String::new(), String::new()));
}

// Currently not going to support this
/*#[test]
fn test_process_line_has_comment_at_end() {
    let text = "WORD==word # Comment at end";
    assert_eq!(process_line(text), ("WORD".to_string(), "word".to_string()));
}*/

#[test]
fn should_return_vector_of_replacements() {
    let text = "word==WORD\n\
            hi==hello";
    let results = vec![
        ("word".to_string(), "WORD".to_string()),
        ("hi".to_string(), "hello".to_string()),
    ];

    assert_eq!(process_file_text(text), results);
}

#[test]
fn should_apply_all_replacements() -> Result<(), Epub2AudiobookError> {
    let replacements = process_file_text(
        "word==WORD\n\
            hi==hello",
    );

    let text = "hi there, word to your brother";
    let expected = "hello there, WORD to your brother";
    let result = process_user_replacements(text, &replacements)?;
    assert_eq!(expected, result);
    Ok(())
}
