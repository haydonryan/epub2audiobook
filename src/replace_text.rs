use crate::{Epub2AudiobookError, compile_regex};

/// Converts money expressions such as `$100` into spoken words.
///
/// # Errors
/// Returns an error if one of the regular expressions fails to compile.
pub fn convert_money_to_words(text: &str) -> Result<String, Epub2AudiobookError> {
    let re = compile_regex(r"\$1$")?;
    let search_text = re.replace_all(text, "one dollar").to_string();

    let re = compile_regex(r"\$([1-9][\.]*[0-9]*\s(million|billion|trillion))")?;
    let search_text = re.replace_all(&search_text, "$1 dollars").to_string();

    let re = compile_regex(r"\$(?<m>[,0-9]+)")?;
    Ok(re.replace_all(&search_text, "$m dollars").to_string())
}

/// Cleans up whitespace, blank lines, and break markers in extracted text.
///
/// # Errors
/// Returns an error if one of the regular expressions fails to compile.
pub fn clean_text(text: &str) -> Result<String, Epub2AudiobookError> {
    let re = compile_regex(r"@BRK#")?;
    let search_text = re.replace_all(text, ".").to_string();

    let re = compile_regex(r"\s*\n")?;
    let search_text = re.replace_all(&search_text, "\n").to_string();

    let re = compile_regex(r"\n+")?;
    let search_text = re.replace_all(&search_text, "\n").to_string();

    let re = compile_regex(r"^\n+")?;
    Ok(re.replace_all(&search_text, "").to_string())
}

/// Expands speed acronyms such as `kph` and `mph` into full words.
///
/// # Errors
/// Returns an error if one of the regular expressions fails to compile.
pub fn convert_speed_from_acronyms_to_full_text(text: &str) -> Result<String, Epub2AudiobookError> {
    // KPH
    let re = compile_regex(r"kph")?;
    let search_text = re.replace_all(text, "kilometers per hour").to_string();

    let re = compile_regex(r"k\.p\.h\.\n")?;
    let search_text = re
        .replace_all(&search_text, "kilometers per hour.\n")
        .to_string();

    let re = compile_regex(r"k\.p\.h\.(\s+[A-Z])")?;
    let search_text = re
        .replace_all(&search_text, "kilometers per hour.$1")
        .to_string();

    let re = compile_regex(r"k\.p\.h\.")?;
    let search_text = re
        .replace_all(&search_text, "kilometers per hour")
        .to_string();

    // MPH
    let re = compile_regex(r"mph")?;
    let search_text = re.replace_all(&search_text, "miles per hour").to_string();

    let re = compile_regex(r"m\.p\.h\.\n")?;
    let search_text = re
        .replace_all(&search_text, "miles per hour.\n")
        .to_string();

    let re = compile_regex(r"m\.p\.h\.(\s+[A-Z])")?;
    let search_text = re
        .replace_all(&search_text, "miles per hour.$1")
        .to_string();

    let re = compile_regex(r"m\.p\.h\.")?;
    Ok(re.replace_all(&search_text, "miles per hour").to_string())
}

#[test]
fn test_convert_money_to_words() -> Result<(), Epub2AudiobookError> {
    // Special Case for a singular
    let text = "$1";
    assert_eq!(convert_money_to_words(text)?, "one dollar");

    let text = "$1.25 million";
    assert_eq!(convert_money_to_words(text)?, "1.25 million dollars");

    let text = "$1 million";
    assert_eq!(convert_money_to_words(text)?, "1 million dollars");

    let text = "$1 billion";
    assert_eq!(convert_money_to_words(text)?, "1 billion dollars");

    let text = "$100 billion";
    assert_eq!(convert_money_to_words(text)?, "100 billion dollars");

    let text = "$1 trillion";
    assert_eq!(convert_money_to_words(text)?, "1 trillion dollars");

    let text = "$100";
    assert_eq!(convert_money_to_words(text)?, "100 dollars");

    let text = "$100,000";
    assert_eq!(convert_money_to_words(text)?, "100,000 dollars");

    let text = "$1,000,000";
    assert_eq!(convert_money_to_words(text)?, "1,000,000 dollars");
    Ok(())
}

#[test]
fn test_convert_money_to_words_multiple_times() -> Result<(), Epub2AudiobookError> {
    let text = "from $1000 to $1,000,000";
    assert_eq!(
        convert_money_to_words(text)?,
        "from 1000 dollars to 1,000,000 dollars"
    );
    Ok(())
}

#[test]
fn should_strip_first_line_if_blank() -> Result<(), Epub2AudiobookError> {
    let text = "\n\ntest\n";
    assert_eq!(clean_text(text)?, "test\n");
    Ok(())
}

#[test]
fn test_strip_blank_lines() -> Result<(), Epub2AudiobookError> {
    let text = "\ntest\n";
    assert_eq!(clean_text(text)?, "test\n");
    Ok(())
}

#[test]
fn test_strip_whitespace_only_lines() -> Result<(), Epub2AudiobookError> {
    let text = "test\n \n\ntest\n";
    assert_eq!(clean_text(text)?, "test\ntest\n");
    Ok(())
}

#[test]
fn should_leave_one_new_line_after_text() -> Result<(), Epub2AudiobookError> {
    let text = "test\n\ntest";
    assert_eq!(clean_text(text)?, "test\ntest");
    Ok(())
}

#[test]
fn should_strip_out_multiple_new_lines() -> Result<(), Epub2AudiobookError> {
    let text = "test\n\n\n\n";
    assert_eq!(clean_text(text)?, "test\n");
    Ok(())
}

#[test]
fn test_convert_break_to_periods() -> Result<(), Epub2AudiobookError> {
    let text = "@BRK#";
    assert_eq!(clean_text(text)?, ".");
    Ok(())
}

#[test]
fn test_strip_spaces_at_end_of_line() -> Result<(), Epub2AudiobookError> {
    let text = "test \n";
    assert_eq!(clean_text(text)?, "test\n");
    Ok(())
}

#[test]
fn test_convert_speed_acronyms() -> Result<(), Epub2AudiobookError> {
    let text = "kph";
    assert_eq!(
        convert_speed_from_acronyms_to_full_text(text)?,
        "kilometers per hour"
    );

    let text = "k.p.h.";
    assert_eq!(
        convert_speed_from_acronyms_to_full_text(text)?,
        "kilometers per hour"
    );
    // Check for m.p.h. being at end of sentence, and keep period
    let text = "k.p.h. The";
    assert_eq!(
        convert_speed_from_acronyms_to_full_text(text)?,
        "kilometers per hour. The"
    );

    // Check for m.p.h. being at end of a paragraph, and keep period
    let text = "k.p.h.\n";
    assert_eq!(
        convert_speed_from_acronyms_to_full_text(text)?,
        "kilometers per hour.\n"
    );

    let text = "mph";
    assert_eq!(
        convert_speed_from_acronyms_to_full_text(text)?,
        "miles per hour"
    );

    let text = "m.p.h.";
    assert_eq!(
        convert_speed_from_acronyms_to_full_text(text)?,
        "miles per hour"
    );
    // Check for m.p.h. being at end of sentence, and keep period
    let text = "m.p.h. The";
    assert_eq!(
        convert_speed_from_acronyms_to_full_text(text)?,
        "miles per hour. The"
    );

    // Check for m.p.h. being at end of a paragraph, and keep period
    let text = "m.p.h.\n";
    assert_eq!(
        convert_speed_from_acronyms_to_full_text(text)?,
        "miles per hour.\n"
    );
    Ok(())
}
