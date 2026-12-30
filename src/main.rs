use clap::Parser;
use epub::doc::EpubDoc;
use regex::Regex;
use scraper::{Html, Selector};
use std::fmt;
use std::fs::File;
use std::io::BufReader;
use std::io::Write;
use std::path::Path;
use std::str;

mod custom_replacements;
mod replace_text;

#[derive(Debug)]
enum Epub2AudiobookError {
    EpubDoesNotExist,
    Io(String),
    InvalidRegex(String),
    InvalidSelector(String),
    InvalidEpub(String),
    MissingMetadata(String),
    MissingResource(String),
}

impl fmt::Display for Epub2AudiobookError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EpubDoesNotExist => write!(f, "EPUB does not exist"),
            Self::Io(message) => write!(f, "{message}"),
            Self::InvalidRegex(message) => write!(f, "Invalid regular expression: {message}"),
            Self::InvalidSelector(message) => write!(f, "Invalid HTML selector: {message}"),
            Self::InvalidEpub(message) => write!(f, "Unable to open EPUB: {message}"),
            Self::MissingMetadata(field) => write!(f, "Missing EPUB metadata: {field}"),
            Self::MissingResource(resource) => write!(f, "Missing EPUB resource: {resource}"),
        }
    }
}

impl std::error::Error for Epub2AudiobookError {}

fn compile_regex(pattern: &str) -> Result<Regex, Epub2AudiobookError> {
    Regex::new(pattern)
        .map_err(|error| Epub2AudiobookError::InvalidRegex(format!("{pattern}: {error}")))
}

fn parse_selector(selector: &str) -> Result<Selector, Epub2AudiobookError> {
    Selector::parse(selector)
        .map_err(|error| Epub2AudiobookError::InvalidSelector(format!("{selector}: {error}")))
}

fn get_title_from_section_tag(html: &str) -> Result<String, Epub2AudiobookError> {
    let document = Html::parse_document(html);
    let selector = parse_selector("section")?;

    let Some(input) = document.select(&selector).next() else {
        return Ok(String::new());
    };

    Ok(input.attr("title").map_or_else(String::new, str::to_string))
}

fn get_title_from_title_tag(html: &str) -> Result<String, Epub2AudiobookError> {
    let document = Html::parse_document(html);
    let selector = parse_selector("title")?;

    let title: String = document
        .select(&selector)
        .flat_map(|element| element.text())
        .collect::<String>();

    Ok(title)
}

/// Return if all the strings are the same (or empty)
///
/// # arguments
/// * `strings` - A Vector of strings to search
fn all_strings_the_same(strings: &[String]) -> bool {
    let Some(first_string) = strings.first() else {
        return true; // Empty vector is considered to have all strings the same
    };

    strings.iter().all(|string| string == first_string)
}

/// Outputs a string to a filename.
///
/// # Arguments
/// * `filename` - The filename(path) to write out to
/// * `contents` - The text string that will be written to the file
///
/// Paths are supported as long as they already exist
fn output_to_file(filename: &str, contents: &str) -> Result<(), Epub2AudiobookError> {
    let mut file = File::create(filename).map_err(|error| {
        Epub2AudiobookError::Io(format!("Could not create file {filename}: {error}"))
    })?;
    file.write_all(contents.as_bytes()).map_err(|error| {
        Epub2AudiobookError::Io(format!(
            "Error writing contents to file {filename}: {error}"
        ))
    })?;
    Ok(())
}

/// Outputs the embedded cover (if exists)
///
/// # Arguments
/// * `directory` - The directory that the cover file will be put in.  It will be named Cover and
///   have the same extension as it was embedded with.
/// * `doc` - the epub object
/// # Returns
/// Nothing as we don't want to fail if there are no embedded covers
fn save_cover(
    directory: &str,
    doc: &mut EpubDoc<BufReader<File>>,
) -> Result<(), Epub2AudiobookError> {
    // Get Cover
    let Some((cover_data, cover_mime)) = doc.get_cover() else {
        return Ok(());
    };

    let extension = match cover_mime.as_str() {
        "image/jpeg" => "jpg",
        _ => "png",
    };

    let filename = format!("{directory}/Cover.{extension}");
    let mut file = File::create(&filename).map_err(|error| {
        Epub2AudiobookError::Io(format!("Could not create cover file {filename}: {error}"))
    })?;
    file.write_all(&cover_data).map_err(|error| {
        Epub2AudiobookError::Io(format!("Error writing cover file {filename}: {error}"))
    })?;
    Ok(())
}

/// Creates the directory structure
///
/// original-text: original txt files before replacement
/// HTML: Original HTML chapter rip
///
/// # Arguments
/// * `output_directory` - the name of the base output directory
/// # Returns
/// * Nothing
fn create_directory_structure(output_directory: &str) -> Result<(), Epub2AudiobookError> {
    let original_text_directory = format!("{output_directory}/original-text");
    let html_directory = format!("{output_directory}/HTML");

    for directory in [output_directory, &original_text_directory, &html_directory] {
        if !Path::new(directory).exists() {
            std::fs::create_dir(directory).map_err(|error| {
                Epub2AudiobookError::Io(format!("Could not create directory {directory}: {error}"))
            })?;
        }
    }
    Ok(())
}

/// Removes invalid characters from filenames
///
/// # Arguments
/// * `input` - The string slice of the filename to sanitize
/// # Returns
/// String of the sanitized filename
fn sanitize_filename(input: &str) -> Result<String, Epub2AudiobookError> {
    let re = compile_regex(r"[^a-zA-Z0-9_./-]")?;
    Ok(re.replace_all(input, "_").to_string())
}

/// Extracts text stream from html
///
/// # Arguments
/// * `html` - String to convert
/// # Returns
/// String of unfiltered text
fn extract_text_from_html(html: &str) -> Result<String, Epub2AudiobookError> {
    let document = Html::parse_document(html);
    let selector = parse_selector("body")?;
    Ok(document
        .select(&selector)
        .flat_map(|element| element.text())
        .collect::<String>())
}

/// Removes `<sup>N</sup>` tags (where N is one or more digits) from HTML.
/// Footnote markers like `<sup class="calibre11">1</sup>` or `<sup>12</sup>` are stripped.
///
/// # Arguments
/// * `html` - The HTML string to filter
/// # Returns
/// String of HTML with numeric superscript tags removed
fn filter_sup_numbers(html: &str) -> Result<String, Epub2AudiobookError> {
    let re = compile_regex(r"<sup[^>]*>\s*[0-9]+\s*</sup>")?;
    Ok(re.replace_all(html, "").to_string())
}

/// Builds a list of chapter titles to use as filenames, and metadata
///
/// # Arguments
/// * `doc` - the epub document
/// # Returns
/// Vector of all the chapter titles (note can contain empty strings, if wasn't able to determine a
/// chapter title.
fn get_chapter_titles(
    doc: &mut EpubDoc<BufReader<File>>,
) -> Result<Vec<String>, Epub2AudiobookError> {
    let number_of_ids = doc.spine.len();
    let mut title_tag_titles: Vec<String> = Vec::new();
    let mut section_tag_titles: Vec<String> = Vec::new();
    let mut toc_titles: Vec<String> = Vec::new();
    let spine = doc.spine.clone();

    for (i, current_section) in spine.iter().enumerate() {
        let Some(resource) = doc.resources.get(&current_section.idref) else {
            return Err(Epub2AudiobookError::MissingResource(
                current_section.idref.clone(),
            ));
        };
        let path = resource.path.clone();
        let text = doc.get_resource_by_path(&path).ok_or_else(|| {
            Epub2AudiobookError::MissingResource(path.to_string_lossy().into_owned())
        })?;
        let html = str::from_utf8(&text).map_err(|error| {
            Epub2AudiobookError::InvalidEpub(format!(
                "Chapter {} is not valid UTF-8: {error}",
                current_section.idref
            ))
        })?;
        let chapter_number = i + 1;

        let path_string: String = path.to_string_lossy().into_owned();
        let idref = &current_section.idref;
        println!(
            "Processing chapter {chapter_number}/{number_of_ids}: Section Name: {idref} Path: {path_string}",
        );

        // Find matching TOC entries, otherwise push an empty string
        let toc_title = doc
            .toc
            .iter()
            .find(|toc| toc.content.to_string_lossy().contains(&path_string))
            .map_or_default(|toc| toc.label.clone());

        toc_titles.push(toc_title.clone());
        println!("  - Title from TOC Tag: <{toc_title}>");

        let title_tag_title = get_title_from_title_tag(html)?;
        if title_tag_title.ne("Cover") {
            title_tag_titles.push(title_tag_title.clone());
            println!("  - Title from Title Tag: <{title_tag_title}>");
        } else {
            println!("  - Title from Title Tag: <{title_tag_title}> - ignoring");
        }

        let section_tag_title = get_title_from_section_tag(html)?;
        section_tag_titles.push(section_tag_title.clone());
        println!("  - Title from Section Tag: <{section_tag_title}>\n");
    }

    println!("Applying Rules to decide Title Source");
    println!("-------------------------------------\n");

    if all_strings_the_same(&title_tag_titles) {
        // Title tag is the same - don't use.
        println!("Title Tags all the same or all empty, don't use");
    }

    if all_strings_the_same(&section_tag_titles) {
        // Title tag is the same - don't use.
        println!("Section Tags all the same or all empty, don't use");
    }
    println!("Hardcoded to use TOC Tags for now.");
    Ok(toc_titles)
}

/// Performs the final processing and outputting of files
///
/// # Arguments
/// * `doc` - the epub document
/// * `titles` - all the chapter titles
/// * `output_directory` - directory to write to.
/// # Returns nothing
fn convert_book(
    doc: &mut EpubDoc<BufReader<File>>,
    titles: &[String],
    output_directory: &str,
    custom_replacement_library: Option<&[(String, String)]>,
) -> Result<(), Epub2AudiobookError> {
    let number_of_ids = doc.spine.len();
    let spine = doc.spine.clone();

    for (i, current_section) in spine.iter().enumerate() {
        let Some(resource) = doc.resources.get(&current_section.idref) else {
            return Err(Epub2AudiobookError::MissingResource(
                current_section.idref.clone(),
            ));
        };
        let path = resource.path.clone();
        let text = doc.get_resource_by_path(&path).ok_or_else(|| {
            Epub2AudiobookError::MissingResource(path.to_string_lossy().into_owned())
        })?;
        let html = str::from_utf8(&text).map_err(|error| {
            Epub2AudiobookError::InvalidEpub(format!(
                "Chapter {} is not valid UTF-8: {error}",
                current_section.idref
            ))
        })?;
        let chapter_number = i + 1;
        let idref = &current_section.idref;
        let Some(title) = titles.get(i) else {
            return Err(Epub2AudiobookError::MissingMetadata(format!(
                "title for chapter {chapter_number}"
            )));
        };

        let title_to_use = if title.len() > 2 {
            title.as_str()
        } else {
            idref.as_str()
        };

        let filename = if title.len() > 2 {
            format!("{chapter_number:04}_{}", sanitize_filename(title)?)
        } else {
            format!("{chapter_number:04}_{}", sanitize_filename(idref)?)
        };

        println!(
            "Converting Chapter {chapter_number:>3}/{number_of_ids}: {idref:<21} Title Source: TOC    Filename: {filename}"
        );

        output_to_file(
            &format!("{output_directory}/{filename}.title"),
            title_to_use,
        )?;

        output_to_file(&format!("{output_directory}/HTML/{filename}.html"), html)?;

        // Write the original text un changed into the original-text directory
        let html = filter_sup_numbers(html)?;
        let text = extract_text_from_html(&html)?;
        output_to_file(
            &format!("{output_directory}/original-text/{filename}.txt"),
            &text,
        )?;

        // Cleanse the original-text using built in changes
        let mut cleansed_text = replace_text::clean_text(&text)?;
        cleansed_text = replace_text::convert_money_to_words(&cleansed_text)?;
        cleansed_text = replace_text::convert_speed_from_acronyms_to_full_text(&cleansed_text)?;

        // Perform Text Custom Replacements
        if let Some(library) = custom_replacement_library {
            cleansed_text =
                custom_replacements::process_user_replacements(&cleansed_text, library)?;
        }

        // Write the cleansed text to the root output directory
        output_to_file(
            &format!("{output_directory}/{filename}.txt"),
            &cleansed_text,
        )?;
    }
    Ok(())
}

/// Create a bash script to provide environment variables for later steps
///
/// # Arguments
/// * `output_directory` - directory to write to.
/// * `title` - title of the book
/// * `author` - author of the book
/// # Returns nothing
fn create_bash_environment(
    output_directory: &str,
    title: &str,
    author: &str,
) -> Result<(), Epub2AudiobookError> {
    let includes = format!(
        "#!/bin/bash\n \
                            export BOOK_TITLE=\"{title}\" \n \
                            export BOOK_AUTHOR=\"{author}\" \n \
                            export BOOK_COVER=\"cover\" \n",
    );
    // Save the book Title, Author and CoverName to bash script
    output_to_file(&format!("{output_directory}/book.sh"), &includes)
}

#[derive(Parser, Debug)]
#[command(
    name = "epub2audiobook",
    version,
    about = "Convert an EPUB into chapterized text files for TTS processing",
    long_about = None
)]
struct Cli {
    #[arg(value_name = "EPUB_FILE")]
    epub_filename: String,
    #[arg(value_name = "OUTPUT_DIR")]
    output_directory: String,
}

//
// Main Function
//
fn main() -> Result<(), Epub2AudiobookError> {
    let cli = Cli::parse();

    println!("\n=========================");
    println!("= EPUB to TXT Converter =");
    println!("=========================");

    app(&cli.epub_filename, &cli.output_directory)
}

fn app(filename: &str, output_directory: &str) -> Result<(), Epub2AudiobookError> {
    // Check if filename exists:
    if !Path::new(filename).exists() {
        return Err(Epub2AudiobookError::EpubDoesNotExist);
    }

    // Load the EPUB
    let mut doc = EpubDoc::new(filename)
        .map_err(|error| Epub2AudiobookError::InvalidEpub(format!("{filename}: {error}")))?;

    create_directory_structure(output_directory)?;
    // Grab book metadata
    let title = doc
        .get_title()
        .ok_or_else(|| Epub2AudiobookError::MissingMetadata("title".to_string()))?;
    let author = doc
        .mdata("creator")
        .ok_or_else(|| Epub2AudiobookError::MissingMetadata("creator".to_string()))?
        .value
        .clone();
    let number_of_ids = doc.spine.len();
    let number_of_toc = doc.toc.len();

    println!("Title: {title}");
    println!("Author: {author}");
    println!("Number of Sections: {number_of_ids}");
    println!("Number of Items in TOC: {number_of_toc}\n");

    // Save the book cover to the output directory
    save_cover(output_directory, &mut doc)?;

    // Save a file that has title, and author predefined for ffmpeg later on
    create_bash_environment(output_directory, &title, &author)?;

    // Get chapter titles
    println!("Grabbing all title options for book");
    println!("-----------------------------------\n");
    let titles = get_chapter_titles(&mut doc)?;

    // Perform the epub to txt conversion
    println!("\n\nConverting to Chapters");
    println!("----------------------\n");

    let custom_replacement_library =
        custom_replacements::load_custom_replacements("custom-replacements.conf");

    if custom_replacement_library.is_some() {
        println!("\nFound custom text replacement library\n");
    }

    convert_book(
        &mut doc,
        &titles,
        output_directory,
        custom_replacement_library.as_deref(),
    )?;

    println!("\nDone.\n");
    Ok(())
}

// ************
// Bug reporting TESTS
// ************
#[test]
fn invalid_filename_should_not_cause_app_to_panic() {
    let result = std::panic::catch_unwind(|| {
        drop(app("filename-does-not-exist.epub", "/tmp/test-output"));
    });

    assert!(result.is_ok());
}

// ************
// TESTS
// ************

#[test]
fn filter_sup_numbers_removes_simple_sup_number() -> Result<(), Epub2AudiobookError> {
    let html = r#"some text<sup class="calibre11">1</sup> more text"#;
    assert_eq!(filter_sup_numbers(html)?, "some text more text");
    Ok(())
}

#[test]
fn filter_sup_numbers_removes_multiple_sup_numbers() -> Result<(), Epub2AudiobookError> {
    let html = r#"text<sup class="calibre11">1</sup> more<sup>2</sup> end<sup>99</sup>."#;
    assert_eq!(filter_sup_numbers(html)?, "text more end.");
    Ok(())
}

#[test]
fn filter_sup_numbers_ignores_non_numeric_sup() -> Result<(), Epub2AudiobookError> {
    let html = r#"text<sup>*</sup> more<sup class="calibre11">TM</sup> end"#;
    assert_eq!(
        filter_sup_numbers(html)?,
        r#"text<sup>*</sup> more<sup class="calibre11">TM</sup> end"#
    );
    Ok(())
}

#[test]
fn filter_sup_numbers_handles_empty_input() -> Result<(), Epub2AudiobookError> {
    assert_eq!(filter_sup_numbers("")?, "");
    Ok(())
}

#[test]
fn filter_sup_numbers_based_on_howard_hughes_html() -> Result<(), Epub2AudiobookError> {
    let html = r#"<p class="calibre_19">The Hughes clan traced their origins in the New World to the very beginning of colonial America, when Jesse Hughes, of English-Welsh ancestry, settled in Powhatan County, Virginia, a few years after Jamestown was founded in 1607. They were a big-boned people with large ears and long, gangly limbs, often afflicted with hearing impairments, crippling arthritis, and irascible temperaments.<sup class="calibre11">1</sup> As America moved west, so did they—first to Kentucky, then to Illinois, and finally, in 1853, to northeast Missouri.</p>"#;
    let result = filter_sup_numbers(html)?;
    assert!(!result.contains("<sup class=\"calibre11\">1</sup>"));
    assert!(result.contains("irascible temperaments. As America moved west"));
    Ok(())
}

#[test]
fn filter_sup_numbers_does_not_remove_asterisk_sup() -> Result<(), Epub2AudiobookError> {
    let html = r#"The foundation of the Hughes fortune had been laid.<span><a id="filepos96901" href="index_split_045.html#filepos2319695"><sup class="calibre11">*</sup></a></span>"#;
    let result = filter_sup_numbers(html)?;
    assert!(result.contains("<sup class=\"calibre11\">*</sup>"));
    Ok(())
}

#[test]
fn get_title_from_section_tag_handles_empty_string() -> Result<(), Epub2AudiobookError> {
    assert_eq!(get_title_from_section_tag("")?, "");
    Ok(())
}

#[test]
fn get_title_from_section_tag_returns_title() -> Result<(), Epub2AudiobookError> {
    let html = r#"<html xmlns="http://www.w3.org/2000/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" lang="en" xml:lang="en">
        <head>
        <title>title_tag</title>
        <link href="../styles/template.css" rel="stylesheet" type="text/css"/>
        <meta content="urn:uuid" name="meta.content"/>
        </head>
        <body epub:type="bodymatter">
        <section epub:type="bodymatter" id="ch1" title="section_tag">"#;
    assert_eq!(get_title_from_section_tag(html)?, "section_tag");
    Ok(())
}

#[test]
fn get_title_from_section_tag_returns_blank_if_section_tag_missing()
-> Result<(), Epub2AudiobookError> {
    let html = r#"<html xmlns="http://www.w3.org/2000/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" lang="en" xml:lang="en">
        <head>
        <title>title_tag</title>
        <link href="../styles/template.css" rel="stylesheet" type="text/css"/>
        <meta content="urn:uuid" name="meta.content"/>
        </head>
        <body epub:type="bodymatter">"#;
    assert_eq!(get_title_from_section_tag(html)?, "");
    Ok(())
}

#[test]
fn get_title_from_title_tag_handles_empty_string() -> Result<(), Epub2AudiobookError> {
    assert_eq!(get_title_from_title_tag("")?, "");
    Ok(())
}

#[test]
fn get_title_from_title_tag_returns_title() -> Result<(), Epub2AudiobookError> {
    let html = r#"<html xmlns="http://www.w3.org/2000/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" lang="en" xml:lang="en">
        <head>
        <title>title_tag</title>
        <link href="../styles/template.css" rel="stylesheet" type="text/css"/>
        <meta content="urn:uuid" name="meta.content"/>
        </head>
        <body epub:type="bodymatter">
        <section epub:type="bodymatter" id="ch1" title="section_tag">"#;
    assert_eq!(get_title_from_title_tag(html)?, "title_tag");
    Ok(())
}

#[test]
fn get_title_from_title_tag_returns_blank_if_section_tag_missing() -> Result<(), Epub2AudiobookError>
{
    let html = r#"<html xmlns="http://www.w3.org/2000/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" lang="en" xml:lang="en">
        <head>
        <link href="../styles/template.css" rel="stylesheet" type="text/css"/>
        <meta content="urn:uuid" name="meta.content"/>
        </head>
        <body epub:type="bodymatter">"#;
    assert_eq!(get_title_from_title_tag(html)?, "");
    Ok(())
}

#[test]
fn test_sanitize_filename_empty_string() -> Result<(), Epub2AudiobookError> {
    assert_eq!("", sanitize_filename("")?);
    Ok(())
}

// Colons are not allowed in smb storage.
#[test]
fn test_sanitize_filename_replace_colon_with_underscore() -> Result<(), Epub2AudiobookError> {
    assert_eq!("/chapter__1", sanitize_filename("/chapter: 1")?);
    Ok(())
}

// Spaces are not great in some systems.
#[test]
fn test_sanitize_filename_replace_space_with_underscore() -> Result<(), Epub2AudiobookError> {
    assert_eq!("/chapter_1", sanitize_filename("/chapter 1")?);
    Ok(())
}

#[test]
fn test_all_strings_the_same() {
    let strings: Vec<String> = vec!["one".to_string(), "two".to_string(), "three".to_string()];
    assert!(!all_strings_the_same(&strings));

    let strings: Vec<String> = vec!["one".to_string(), "one".to_string(), "one".to_string()];
    assert!(all_strings_the_same(&strings));
}

#[test]
fn test_loading_chapter_titles() -> Result<(), Epub2AudiobookError> {
    // Note: Alice in wonderland was obtained from Project Guttenberg (out of copywrite material) as a test book
    // Alice in wonderland is an example of:
    // TOC Having good chapter names.
    // section name having bad titles (see below)
    // title tag having the book title
    // Processing chapter 11/15: Section Name: item12 Path: OEBPS/4930335415765774629_11-h-9.htm.xhtml
    // - Title from TOC Tag: <CHAPTER IX. The Mock Turtle’s Story>
    // - Title from Title Tag: <Alice’s Adventures in Wonderland | Project Gutenberg>
    // - Title from Section Tag: <>
    //                            section name
    // Converting Chapter   1/15: coverpage-wrapper     Title Source: TOC    Filename: alice-test/0001_coverpage-wrapper
    // Converting Chapter   2/15: pg-header             Title Source: TOC    Filename: alice-test/0002_Alice_s_Adventures_in_Wonderland
    // Converting Chapter   3/15: item4                 Title Source: TOC    Filename: alice-test/0003_CHAPTER_I._Down_the_Rabbit-Hole
    // Converting Chapter   4/15: item5                 Title Source: TOC    Filename: alice-test/0004_CHAPTER_II._The_Pool_of_Tears
    // Converting Chapter   5/15: item6                 Title Source: TOC    Filename: alice-test/0005_CHAPTER_III._A_Caucus-Race_and_a_Long_Tale
    // Converting Chapter   6/15: item7                 Title Source: TOC    Filename: alice-test/0006_CHAPTER_IV._The_Rabbit_Sends_in_a_Little_Bill
    // Converting Chapter   7/15: item8                 Title Source: TOC    Filename: alice-test/0007_CHAPTER_V._Advice_from_a_Caterpillar
    // Converting Chapter   8/15: item9                 Title Source: TOC    Filename: alice-test/0008_CHAPTER_VI._Pig_and_Pepper
    // Converting Chapter   9/15: item10                Title Source: TOC    Filename: alice-test/0009_CHAPTER_VII._A_Mad_Tea-Party
    // Converting Chapter  10/15: item11                Title Source: TOC    Filename: alice-test/0010_CHAPTER_VIII._The_Queen_s_Croquet-Ground
    // Converting Chapter  11/15: item12                Title Source: TOC    Filename: alice-test/0011_CHAPTER_IX._The_Mock_Turtle_s_Story
    // Converting Chapter  12/15: item13                Title Source: TOC    Filename: alice-test/0012_CHAPTER_X._The_Lobster_Quadrille
    // Converting Chapter  13/15: item14                Title Source: TOC    Filename: alice-test/0013_CHAPTER_XI._Who_Stole_the_Tarts_
    // Converting Chapter  14/15: item15                Title Source: TOC    Filename: alice-test/0014_CHAPTER_XII._Alice_s_Evidence
    // Converting Chapter  15/15: pg-footer             Title Source: TOC    Filename: alice-test/0015_THE_FULL_PROJECT_GUTENBERG_LICENSE
    let fixture = "fixtures/alice_in_wonderland_by_lewis_carroll.epub";
    let doc = EpubDoc::new(fixture)
        .map_err(|error| Epub2AudiobookError::InvalidEpub(format!("{fixture}: {error}")))?;
    let mut doc = doc;
    let titles = get_chapter_titles(&mut doc)?;

    assert_eq!(titles[4], "CHAPTER III. A Caucus-Race and a Long Tale");
    Ok(())
}
