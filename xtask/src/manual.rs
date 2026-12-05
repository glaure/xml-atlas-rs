//! `cargo xtask manual-docx`: the developer manual in `docs/development/` as Word documents
//! (`docs/spec/developer_manual.md`, DEV-21 to DEV-28).
//!
//! The chapters are read with `pulldown-cmark` and written as WordprocessingML by this
//! module; there is no Pandoc and no Word library. Only the Markdown the manual uses is
//! understood: headings, paragraphs, lists, code blocks, tables, emphasis, inline code,
//! links and SVG pictures. Anything else stops the build with its file and line, before a
//! file is written (DEV-25). Each picture is an SVG with a PNG copy drawn by `resvg`, for
//! programs that cannot show SVG (DEV-23). Nothing depends on the time, so one commit gives
//! the same bytes every time (DEV-26).

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::io::{Cursor, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use anyhow::{Context, bail};
use pulldown_cmark::{Alignment, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use resvg::{tiny_skia, usvg};

/// Where links to repository files point: the file at the commit the manual is made from.
const REPOSITORY: &str = "https://github.com/glaure/xml-atlas-rs";
/// The one document of the whole manual.
const SINGLE_FILE: &str = "xml-atlas-developer-manual.docx";
const SUBTITLE: &str = "How XML Atlas is built, and how to work on it";

/// A4 with margins of 2 cm, in twentieths of a point.
const PAGE_W: u32 = 11906;
const PAGE_H: u32 = 16838;
const MARGIN: u32 = 1134;
const TEXT_W: u32 = PAGE_W - 2 * MARGIN;
const EMU_PER_TWIP: f32 = 635.0;
const EMU_PER_PX: f32 = 9525.0;
/// The PNG copy of a picture is drawn at this many times its size, to stay sharp in print.
const PNG_SCALE: f32 = 3.0;
/// Indentation of list level n is (n + 1) times this; the marker hangs into it.
const LIST_INDENT: u32 = 432;
const HANGING: u32 = 288;

/// The colours of the diagrams and of XML syntax, for header, footer and headings.
const GREY: &str = "64748B";
const TAG: &str = "1D4ED8";
const ATTR: &str = "7C3AED";
const VALUE: &str = "047857";
const NAVY: &str = "1E3A8A";

const NS: &str = concat!(
    r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" "#,
    r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" "#,
    r#"xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" "#,
    r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" "#,
    r#"xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture""#
);
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// A chapter of the manual: its file in `docs/development/`, its title and its text.
struct Chapter {
    file: String,
    title: String,
    markdown: String,
}

/// The manual as one commit has it.
struct Manual {
    root: PathBuf,
    version: String,
    commit: String,
    chapters: Vec<Chapter>,
}

/// One document for the whole manual, or one per chapter (`--split`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    Single,
    Split,
}

/// Where a link goes.
enum Target {
    /// A heading in this document, by bookmark.
    Here(String),
    /// Another document of `--split`, and a heading in it.
    OtherDocument(String, Option<String>),
    /// A web address.
    Web(String),
}

/// One Word document being written.
struct Doc<'m> {
    manual: &'m Manual,
    layout: Layout,
    fonts: Arc<usvg::fontdb::Database>,
    /// Relationships after the fixed ones: id, type, target, external.
    rels: Vec<(String, &'static str, String, bool)>,
    web_rels: HashMap<String, String>,
    media: Vec<(String, Vec<u8>)>,
    /// Each list's numbering: `None` for bullets, else the level and first number.
    nums: Vec<Option<(u32, u64)>>,
    bullets: Option<u32>,
    next_id: u32,
    /// Headings of levels 1 and 2 for the contents: level, bookmark, text.
    toc: Vec<(u32, String, String)>,
    bookmarks: HashSet<String>,
    /// Links inside the document: bookmark, and where the link is, for the check.
    links: Vec<(String, String)>,
}

/// A paragraph being written.
#[derive(Default)]
struct Para {
    style: Option<&'static str>,
    num: Option<(u32, u32)>,
    indent: Option<u32>,
    after: Option<u32>,
    jc: Option<&'static str>,
    runs: String,
    plain: String,
    picture: bool,
}

/// A list being written: its numbering, and whether its current item has had a block yet.
struct List {
    num: u32,
    first: bool,
}

/// A table being written; it is put out at its end, when the widths are known.
struct Table {
    aligns: Vec<Alignment>,
    rows: Vec<(bool, Vec<(String, usize)>)>,
}

/// What a chapter's Markdown has open while it is read.
#[derive(Default)]
struct State {
    out: String,
    para: Option<Para>,
    lists: Vec<List>,
    table: Option<Table>,
    heading: Option<u32>,
    code: Option<String>,
    picture: Option<(String, String)>,
    bold: u32,
    italic: u32,
    link: bool,
    slugs: HashMap<String, u32>,
}

/// Writes the manual as Word documents into `out` (`target/dist` by default): one for the
/// whole manual, or with `split` one per chapter. Nothing is written when any of them fails.
pub fn manual_docx(root: &Path, out: Option<PathBuf>, split: bool) -> anyhow::Result<()> {
    let manual = Manual::read(root)?;
    let fonts = system_fonts();
    let dir = out.unwrap_or_else(|| root.join("target").join("dist"));
    let mut files = Vec::new();
    if split {
        for chapter in &manual.chapters {
            let bytes = build(&manual, &[chapter], Layout::Split, fonts.clone())?;
            files.push((dir.join(docx_name(&chapter.file)), bytes));
        }
    } else {
        let all: Vec<&Chapter> = manual.chapters.iter().collect();
        files.push((
            dir.join(SINGLE_FILE),
            build(&manual, &all, Layout::Single, fonts)?,
        ));
    }
    fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    for (path, bytes) in files {
        let tmp = path.with_extension("docx.tmp");
        fs::write(&tmp, &bytes).with_context(|| format!("writing {}", tmp.display()))?;
        fs::rename(&tmp, &path).with_context(|| format!("writing {}", path.display()))?;
        println!("{}", path.display());
    }
    Ok(())
}

impl Manual {
    /// The chapters in the order of the entry's table, the version and the commit.
    fn read(root: &Path) -> anyhow::Result<Self> {
        let dir = root.join("docs/development");
        let entry = fs::read_to_string(dir.join("README.md")).context("reading the manual")?;
        let mut order = vec!["README.md".to_string()];
        for target in link_targets(&entry) {
            if target.ends_with(".md") && !target.contains('/') && !order.contains(&target) {
                order.push(target);
            }
        }
        let mut chapters = Vec::new();
        for file in order {
            let markdown = fs::read_to_string(dir.join(&file))
                .with_context(|| format!("reading docs/development/{file}"))?;
            let title = markdown
                .lines()
                .find_map(|l| l.strip_prefix("# "))
                .with_context(|| format!("docs/development/{file} has no title"))?
                .to_string();
            chapters.push(Chapter {
                file,
                title,
                markdown,
            });
        }
        let git = Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(root)
            .output()
            .context("running git, which names the commit the manual is made from")?;
        if !git.status.success() {
            bail!("git rev-parse HEAD failed: the manual is made from a git checkout");
        }
        Ok(Self {
            root: root.to_path_buf(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            commit: String::from_utf8(git.stdout)?.trim().to_string(),
            chapters,
        })
    }

    fn short_commit(&self) -> &str {
        &self.commit[..self.commit.len().min(12)]
    }
}

/// The Word document of `chapters`.
fn build(
    manual: &Manual,
    chapters: &[&Chapter],
    layout: Layout,
    fonts: Arc<usvg::fontdb::Database>,
) -> anyhow::Result<Vec<u8>> {
    let mut doc = Doc {
        manual,
        layout,
        fonts,
        rels: Vec::new(),
        web_rels: HashMap::new(),
        media: Vec::new(),
        nums: Vec::new(),
        bullets: None,
        next_id: 1,
        toc: Vec::new(),
        bookmarks: HashSet::new(),
        links: Vec::new(),
    };
    let mut body = String::new();
    for chapter in chapters {
        body.push_str(&doc.chapter(chapter)?);
    }
    for (bookmark, at) in &doc.links {
        if !doc.bookmarks.contains(bookmark) {
            bail!("{at}: the link leads to no heading of the manual");
        }
    }
    let front = match layout {
        Layout::Single => {
            let title = doc.picture(title_svg(manual).as_bytes(), "XML Atlas developer manual")?;
            format!(
                r#"<w:p><w:pPr><w:spacing w:before="0" w:after="0"/><w:jc w:val="center"/></w:pPr>{title}</w:p>{}"#,
                doc.contents()
            )
        }
        Layout::Split => String::new(),
    };
    let title_page = if layout == Layout::Single {
        "<w:titlePg/>"
    } else {
        ""
    };
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document {NS}><w:body>{front}{body}<w:sectPr><w:headerReference w:type="default" r:id="rIdHeader"/><w:footerReference w:type="default" r:id="rIdFooter"/><w:pgSz w:w="{PAGE_W}" w:h="{PAGE_H}"/><w:pgMar w:top="{MARGIN}" w:right="{MARGIN}" w:bottom="{MARGIN}" w:left="{MARGIN}" w:header="567" w:footer="567" w:gutter="0"/>{title_page}</w:sectPr></w:body></w:document>"#
    );
    let title = match layout {
        Layout::Single => format!("XML Atlas developer manual {}", manual.version),
        Layout::Split => format!("XML Atlas developer manual: {}", chapters[0].title),
    };
    let mut parts: Vec<(String, Vec<u8>)> = vec![
        ("[Content_Types].xml".into(), content_types().into()),
        ("_rels/.rels".into(), package_rels().into()),
        ("docProps/core.xml".into(), core_props(&title).into()),
        ("docProps/app.xml".into(), app_props().into()),
        ("word/document.xml".into(), document.into()),
        (
            "word/_rels/document.xml.rels".into(),
            doc.document_rels().into(),
        ),
        ("word/styles.xml".into(), styles().into()),
        ("word/numbering.xml".into(), doc.numbering().into()),
        ("word/settings.xml".into(), settings().into()),
        ("word/header1.xml".into(), header().into()),
        ("word/footer1.xml".into(), footer(manual).into()),
    ];
    parts.append(&mut doc.media);
    package(parts)
}

impl Doc<'_> {
    /// The body of one chapter.
    fn chapter(&mut self, chapter: &Chapter) -> anyhow::Result<String> {
        let mut st = State::default();
        let parser = Parser::new_ext(&chapter.markdown, Options::ENABLE_TABLES);
        for (event, range) in parser.into_offset_iter() {
            let at = || {
                format!(
                    "docs/development/{}:{}",
                    chapter.file,
                    line_of(&chapter.markdown, range.start)
                )
            };
            match event {
                Event::Start(tag) => self.start(&mut st, chapter, tag, &at)?,
                Event::End(end) => self.end(&mut st, chapter, end, &at)?,
                Event::Text(text) => {
                    if let Some((_, alt)) = &mut st.picture {
                        alt.push_str(&text);
                    } else if let Some(code) = &mut st.code {
                        code.push_str(&text);
                    } else {
                        st.text(&text, false);
                    }
                }
                Event::Code(text) => st.text(&text, true),
                Event::SoftBreak => {
                    if let Some((_, alt)) = &mut st.picture {
                        alt.push(' ');
                    } else {
                        st.text(" ", false);
                    }
                }
                Event::HardBreak => st.open().runs.push_str("<w:r><w:br/></w:r>"),
                other => bail!(
                    "{}: {} is not supported in the Word manual",
                    at(),
                    describe(&other)
                ),
            }
        }
        st.flush();
        Ok(st.out)
    }

    fn start(
        &mut self,
        st: &mut State,
        chapter: &Chapter,
        tag: Tag,
        at: &dyn Fn() -> String,
    ) -> anyhow::Result<()> {
        match tag {
            Tag::Paragraph => {
                st.flush();
                st.open();
            }
            Tag::Heading { level, .. } => {
                st.flush();
                let level = heading_level(level);
                st.heading = Some(level);
                st.para = Some(Para {
                    style: Some(["Heading1", "Heading2", "Heading3"][(level.min(3) - 1) as usize]),
                    ..Para::default()
                });
            }
            Tag::List(start) => {
                st.flush();
                let level = st.lists.len() as u32;
                let num = self.list_numbering(start.map(|s| (level, s)));
                st.lists.push(List { num, first: true });
            }
            Tag::Item => {
                st.flush();
                if let Some(list) = st.lists.last_mut() {
                    list.first = true;
                }
            }
            Tag::CodeBlock(_) => {
                st.flush();
                st.code = Some(String::new());
            }
            Tag::Table(aligns) => {
                st.flush();
                st.table = Some(Table {
                    aligns,
                    rows: Vec::new(),
                });
            }
            Tag::TableHead => {
                st.bold += 1;
                st.table_mut().rows.push((true, Vec::new()));
            }
            Tag::TableRow => st.table_mut().rows.push((false, Vec::new())),
            Tag::TableCell => {
                let table = st.table_mut();
                let column = table.rows.last().map_or(0, |r| r.1.len());
                let jc = match table.aligns.get(column) {
                    Some(Alignment::Center) => Some("center"),
                    Some(Alignment::Right) => Some("right"),
                    _ => None,
                };
                st.para = Some(Para {
                    style: Some("Compact"),
                    jc,
                    ..Para::default()
                });
            }
            Tag::Emphasis => st.italic += 1,
            Tag::Strong => st.bold += 1,
            Tag::Link { dest_url, .. } => {
                let open = match self.target(chapter, &dest_url)? {
                    Target::Here(bookmark) => {
                        self.links
                            .push((bookmark.clone(), format!("{} ({dest_url})", at())));
                        format!(r#"<w:hyperlink w:anchor="{bookmark}" w:history="1">"#)
                    }
                    Target::OtherDocument(file, anchor) => {
                        let id = self.relationship("hyperlink", file, true);
                        match anchor {
                            Some(a) => {
                                format!(r#"<w:hyperlink r:id="{id}" w:anchor="{a}" w:history="1">"#)
                            }
                            None => format!(r#"<w:hyperlink r:id="{id}" w:history="1">"#),
                        }
                    }
                    Target::Web(url) => {
                        let id = self.web_relationship(&url);
                        format!(r#"<w:hyperlink r:id="{id}" w:history="1">"#)
                    }
                };
                st.open().runs.push_str(&open);
                st.link = true;
            }
            Tag::Image { dest_url, .. } => {
                st.open();
                st.picture = Some((dest_url.to_string(), String::new()));
            }
            Tag::HtmlBlock => bail!("{}: HTML is not supported in the Word manual", at()),
            other => bail!("{}: {other:?} is not supported in the Word manual", at()),
        }
        Ok(())
    }

    fn end(
        &mut self,
        st: &mut State,
        chapter: &Chapter,
        end: TagEnd,
        at: &dyn Fn() -> String,
    ) -> anyhow::Result<()> {
        match end {
            TagEnd::Paragraph | TagEnd::Item => st.flush(),
            TagEnd::Heading(_) => {
                let level = st.heading.take().unwrap_or(1);
                let para = st.para.take().unwrap_or_default();
                let id = heading_id(chapter, level, &para.plain, &mut st.slugs);
                let bookmark = bookmark_name(&id);
                let n = self.id();
                if level <= 2 {
                    self.toc
                        .push((level, bookmark.clone(), para.plain.trim().to_string()));
                }
                self.bookmarks.insert(bookmark.clone());
                let _ = write!(
                    st.out,
                    r#"<w:p>{}<w:bookmarkStart w:id="{n}" w:name="{bookmark}"/>{}<w:bookmarkEnd w:id="{n}"/></w:p>"#,
                    para.properties(),
                    para.runs
                );
            }
            TagEnd::List(_) => {
                st.flush();
                st.lists.pop();
            }
            TagEnd::CodeBlock => {
                let code = st.code.take().unwrap_or_default();
                let indent = st.list_continuation();
                let mut runs = String::new();
                for (i, line) in code.trim_end_matches('\n').split('\n').enumerate() {
                    if i > 0 {
                        runs.push_str("<w:r><w:br/></w:r>");
                    }
                    if !line.is_empty() {
                        let line = line.replace('\t', "    ");
                        let _ = write!(
                            runs,
                            r#"<w:r><w:t xml:space="preserve">{}</w:t></w:r>"#,
                            esc(&line)
                        );
                    }
                }
                let para = Para {
                    style: Some("SourceCode"),
                    indent,
                    ..Para::default()
                };
                let _ = write!(st.out, "<w:p>{}{runs}</w:p>", para.properties());
            }
            TagEnd::TableHead => st.bold -= 1,
            TagEnd::TableRow => {}
            TagEnd::TableCell => {
                let para = st.para.take().unwrap_or_default();
                let len = para.plain.chars().count();
                let xml = format!("<w:p>{}{}</w:p>", para.properties(), para.runs);
                if let Some(row) = st.table_mut().rows.last_mut() {
                    row.1.push((xml, len));
                }
            }
            TagEnd::Table => {
                if let Some(table) = st.table.take() {
                    st.out.push_str(&table.xml());
                }
            }
            TagEnd::Emphasis => st.italic -= 1,
            TagEnd::Strong => st.bold -= 1,
            TagEnd::Link => {
                st.open().runs.push_str("</w:hyperlink>");
                st.link = false;
            }
            TagEnd::Image => {
                let (dest, alt) = st.picture.take().unwrap_or_default();
                if !dest.ends_with(".svg") {
                    bail!("{}: only SVG pictures are supported (DEV-28): {dest}", at());
                }
                let path = self.manual.root.join("docs/development").join(&dest);
                let svg = fs::read(&path).with_context(|| format!("{}: reading {dest}", at()))?;
                let run = self.picture(&svg, alt.trim())?;
                let para = st.open();
                para.runs.push_str(&run);
                para.picture = true;
            }
            other => bail!("{}: {other:?} is not supported in the Word manual", at()),
        }
        Ok(())
    }

    /// Where a link of `chapter` goes.
    fn target(&self, chapter: &Chapter, dest: &str) -> anyhow::Result<Target> {
        if dest.contains("://") || dest.starts_with("mailto:") {
            return Ok(Target::Web(dest.to_string()));
        }
        let (path, anchor) = match dest.split_once('#') {
            Some((p, a)) => (p, Some(a)),
            None => (dest, None),
        };
        let to_chapter = if path.is_empty() {
            Some(chapter)
        } else {
            self.manual.chapters.iter().find(|c| c.file == path)
        };
        if let Some(to) = to_chapter {
            let id = match anchor {
                Some(a) => format!("{}--{a}", chapter_id(&to.file)),
                None => chapter_id(&to.file),
            };
            return Ok(match self.layout {
                Layout::Split if to.file != chapter.file => {
                    Target::OtherDocument(docx_name(&to.file), anchor.map(|_| bookmark_name(&id)))
                }
                _ => Target::Here(bookmark_name(&id)),
            });
        }
        let file = normalize(&format!("docs/development/{path}"))
            .with_context(|| format!("the link {dest} leads out of the repository"))?;
        let anchor = anchor.map(|a| format!("#{a}")).unwrap_or_default();
        Ok(Target::Web(format!(
            "{REPOSITORY}/blob/{}/{file}{anchor}",
            self.manual.commit
        )))
    }

    /// A run holding the picture `svg` at its size, no wider than the text: the SVG, and a
    /// PNG copy for programs that cannot show SVG.
    fn picture(&mut self, svg: &[u8], alt: &str) -> anyhow::Result<String> {
        let options = usvg::Options {
            fontdb: self.fonts.clone(),
            ..usvg::Options::default()
        };
        let tree = usvg::Tree::from_data(svg, &options).context("reading an SVG picture")?;
        let size = tree.size();
        let (w, h) = (size.width(), size.height());
        let (pw, ph) = ((w * PNG_SCALE).ceil() as u32, (h * PNG_SCALE).ceil() as u32);
        let mut pixmap = tiny_skia::Pixmap::new(pw, ph).context("an SVG picture has no size")?;
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(PNG_SCALE, PNG_SCALE),
            &mut pixmap.as_mut(),
        );
        let png = pixmap.encode_png().context("encoding a PNG copy")?;

        let n = self.media.len() / 2 + 1;
        let svg_id = self.relationship("image", format!("media/picture{n}.svg"), false);
        let png_id = self.relationship("image", format!("media/picture{n}.png"), false);
        self.media
            .push((format!("word/media/picture{n}.svg"), svg.to_vec()));
        self.media.push((format!("word/media/picture{n}.png"), png));

        let max = TEXT_W as f32 * EMU_PER_TWIP;
        let mut cx = w * EMU_PER_PX;
        let mut cy = h * EMU_PER_PX;
        if cx > max {
            cy *= max / cx;
            cx = max;
        }
        let (cx, cy) = (cx.round() as u64, cy.round() as u64);
        let id = self.id();
        let alt = esc(alt);
        Ok(format!(
            r#"<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{id}" name="Picture {id}" descr="{alt}"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="{id}" name="picture{n}.svg" descr="{alt}"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="{png_id}"><a:extLst><a:ext uri="{{96DAC541-7B7A-43D3-8B79-37D633B846F1}}"><asvg:svgBlip xmlns:asvg="http://schemas.microsoft.com/office/drawing/2016/SVG/main" r:embed="{svg_id}"/></a:ext></a:extLst></a:blip><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
        ))
    }

    /// The table of contents on a page of its own: each chapter and section a link to its
    /// heading. It is the result of a TOC field, so Word can update it with page numbers.
    fn contents(&self) -> String {
        let mut xml = String::from(
            r#"<w:p><w:pPr><w:pStyle w:val="TOCHeading"/></w:pPr><w:r><w:t>Contents</w:t></w:r></w:p>"#,
        );
        let last = self.toc.len().saturating_sub(1);
        for (i, (level, bookmark, text)) in self.toc.iter().enumerate() {
            let begin = if i == 0 {
                r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-2" \h \z \u </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>"#
            } else {
                ""
            };
            let end = if i == last {
                r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#
            } else {
                ""
            };
            let _ = write!(
                xml,
                r#"<w:p><w:pPr><w:pStyle w:val="TOC{level}"/></w:pPr>{begin}<w:hyperlink w:anchor="{bookmark}" w:history="1"><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:hyperlink>{end}</w:p>"#,
                esc(text)
            );
        }
        xml
    }

    /// A new list numbering: bullets share one, each numbered list starts again.
    fn list_numbering(&mut self, ordered: Option<(u32, u64)>) -> u32 {
        if ordered.is_none()
            && let Some(n) = self.bullets
        {
            return n;
        }
        self.nums.push(ordered);
        let n = self.nums.len() as u32;
        if ordered.is_none() {
            self.bullets = Some(n);
        }
        n
    }

    fn relationship(&mut self, kind: &'static str, target: String, external: bool) -> String {
        let id = format!("rId{}", self.rels.len() + 10);
        self.rels.push((id.clone(), kind, target, external));
        id
    }

    fn web_relationship(&mut self, url: &str) -> String {
        if let Some(id) = self.web_rels.get(url) {
            return id.clone();
        }
        let id = self.relationship("hyperlink", url.to_string(), true);
        self.web_rels.insert(url.to_string(), id.clone());
        id
    }

    fn id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    fn document_rels(&self) -> String {
        let mut xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdStyles" Type="{REL}/styles" Target="styles.xml"/><Relationship Id="rIdNumbering" Type="{REL}/numbering" Target="numbering.xml"/><Relationship Id="rIdSettings" Type="{REL}/settings" Target="settings.xml"/><Relationship Id="rIdHeader" Type="{REL}/header" Target="header1.xml"/><Relationship Id="rIdFooter" Type="{REL}/footer" Target="footer1.xml"/>"#
        );
        for (id, kind, target, external) in &self.rels {
            let mode = if *external {
                r#" TargetMode="External""#
            } else {
                ""
            };
            let _ = write!(
                xml,
                r#"<Relationship Id="{id}" Type="{REL}/{kind}" Target="{}"{mode}/>"#,
                esc(target)
            );
        }
        xml.push_str("</Relationships>");
        xml
    }

    /// Bullets (abstract 0) and numbers (abstract 1), four levels each; one `w:num` per
    /// numbered list, so that each starts at its own first number.
    fn numbering(&self) -> String {
        let level = |i: u32, format: &str, text: &str| {
            let left = LIST_INDENT * (i + 1);
            format!(
                r#"<w:lvl w:ilvl="{i}"><w:start w:val="1"/><w:numFmt w:val="{format}"/><w:lvlText w:val="{text}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{left}" w:hanging="{HANGING}"/></w:pPr></w:lvl>"#
            )
        };
        let mut xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:numbering {NS}><w:abstractNum w:abstractNumId="0"><w:multiLevelType w:val="hybridMultilevel"/>"#
        );
        for (i, bullet) in ["•", "◦", "▪", "•"].iter().enumerate() {
            xml.push_str(&level(i as u32, "bullet", bullet));
        }
        xml.push_str(r#"</w:abstractNum><w:abstractNum w:abstractNumId="1"><w:multiLevelType w:val="hybridMultilevel"/>"#);
        for i in 0..4 {
            xml.push_str(&level(i, "decimal", &format!("%{}.", i + 1)));
        }
        xml.push_str("</w:abstractNum>");
        for (n, ordered) in self.nums.iter().enumerate() {
            let n = n + 1;
            match ordered {
                None => {
                    let _ = write!(
                        xml,
                        r#"<w:num w:numId="{n}"><w:abstractNumId w:val="0"/></w:num>"#
                    );
                }
                Some((ilvl, start)) => {
                    let _ = write!(
                        xml,
                        r#"<w:num w:numId="{n}"><w:abstractNumId w:val="1"/><w:lvlOverride w:ilvl="{ilvl}"><w:startOverride w:val="{start}"/></w:lvlOverride></w:num>"#
                    );
                }
            }
        }
        xml.push_str("</w:numbering>");
        xml
    }
}

impl State {
    /// The open paragraph, opened if there is none: in a list, the first block of an item
    /// carries its marker and the others are indented under it.
    fn open(&mut self) -> &mut Para {
        if self.para.is_none() {
            let mut para = Para::default();
            let depth = self.lists.len() as u32;
            if let Some(list) = self.lists.last_mut() {
                if list.first {
                    para.num = Some((depth - 1, list.num));
                    list.first = false;
                } else {
                    para.indent = Some(LIST_INDENT * depth);
                }
                para.after = Some(60);
            }
            self.para = Some(para);
        }
        self.para.as_mut().expect("opened above")
    }

    /// Puts out the open paragraph, if it holds anything.
    fn flush(&mut self) {
        let mut out = std::mem::take(&mut self.out);
        self.close(&mut out);
        self.out = out;
    }

    fn close(&mut self, out: &mut String) {
        if let Some(mut para) = self.para.take()
            && !para.runs.is_empty()
        {
            if para.picture && para.plain.trim().is_empty() {
                para.jc = Some("center");
            }
            let _ = write!(out, "<w:p>{}{}</w:p>", para.properties(), para.runs);
        }
    }

    /// The indentation of a block that continues a list item, which takes its first block.
    fn list_continuation(&mut self) -> Option<u32> {
        let depth = self.lists.len() as u32;
        let list = self.lists.last_mut()?;
        list.first = false;
        Some(LIST_INDENT * depth)
    }

    fn text(&mut self, text: &str, code: bool) {
        let (bold, italic, link) = (self.bold > 0, self.italic > 0, self.link);
        let para = self.open();
        para.plain.push_str(text);
        let mut rpr = String::new();
        if link {
            rpr.push_str(r#"<w:rStyle w:val="Hyperlink"/>"#);
            if code {
                rpr.push_str(
                    r#"<w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:cs="Consolas"/>"#,
                );
            }
        } else if code {
            rpr.push_str(r#"<w:rStyle w:val="VerbatimChar"/>"#);
        }
        if bold {
            rpr.push_str("<w:b/>");
        }
        if italic {
            rpr.push_str("<w:i/>");
        }
        let rpr = if rpr.is_empty() {
            rpr
        } else {
            format!("<w:rPr>{rpr}</w:rPr>")
        };
        let _ = write!(
            para.runs,
            r#"<w:r>{rpr}<w:t xml:space="preserve">{}</w:t></w:r>"#,
            esc(text)
        );
    }

    fn table_mut(&mut self) -> &mut Table {
        self.table.get_or_insert_with(|| Table {
            aligns: Vec::new(),
            rows: Vec::new(),
        })
    }
}

impl Para {
    /// `w:pPr`, its children in the order the schema requires.
    fn properties(&self) -> String {
        let mut p = String::new();
        if let Some(style) = self.style {
            let _ = write!(p, r#"<w:pStyle w:val="{style}"/>"#);
        }
        if let Some((ilvl, num)) = self.num {
            let _ = write!(
                p,
                r#"<w:numPr><w:ilvl w:val="{ilvl}"/><w:numId w:val="{num}"/></w:numPr>"#
            );
        }
        if let Some(after) = self.after {
            let _ = write!(p, r#"<w:spacing w:after="{after}"/>"#);
        }
        if let Some(left) = self.indent {
            let _ = write!(p, r#"<w:ind w:left="{left}"/>"#);
        }
        if let Some(jc) = self.jc {
            let _ = write!(p, r#"<w:jc w:val="{jc}"/>"#);
        }
        if p.is_empty() {
            p
        } else {
            format!("<w:pPr>{p}</w:pPr>")
        }
    }
}

impl Table {
    /// The table at the width of the text, its columns as wide as their longest cell asks,
    /// the header row repeated on each page and the other rows striped.
    fn xml(&self) -> String {
        let columns = self.rows.iter().map(|r| r.1.len()).max().unwrap_or(0);
        if columns == 0 {
            return String::new();
        }
        let weights: Vec<f32> = (0..columns)
            .map(|c| {
                let longest = self
                    .rows
                    .iter()
                    .filter_map(|r| r.1.get(c))
                    .map(|cell| cell.1)
                    .max();
                longest.unwrap_or(0).clamp(6, 48) as f32
            })
            .collect();
        let total: f32 = weights.iter().sum();
        let mut widths: Vec<u32> = weights
            .iter()
            .map(|w| (w / total * TEXT_W as f32) as u32)
            .collect();
        let used: u32 = widths.iter().sum();
        if let Some(last) = widths.last_mut() {
            *last += TEXT_W - used;
        }
        let border = r#"w:val="single" w:sz="4" w:space="0" w:color="CBD5E1""#;
        let mut xml = format!(
            r#"<w:tbl><w:tblPr><w:tblW w:w="{TEXT_W}" w:type="dxa"/><w:tblBorders><w:top {border}/><w:left {border}/><w:bottom {border}/><w:right {border}/><w:insideH {border}/><w:insideV {border}/></w:tblBorders><w:tblLayout w:type="fixed"/><w:tblCellMar><w:top w:w="40" w:type="dxa"/><w:left w:w="100" w:type="dxa"/><w:bottom w:w="40" w:type="dxa"/><w:right w:w="100" w:type="dxa"/></w:tblCellMar></w:tblPr><w:tblGrid>"#
        );
        for w in &widths {
            let _ = write!(xml, r#"<w:gridCol w:w="{w}"/>"#);
        }
        xml.push_str("</w:tblGrid>");
        let mut body_row = 0;
        for (header, cells) in &self.rows {
            let fill = if *header {
                Some("EFF6FF")
            } else {
                body_row += 1;
                (body_row % 2 == 0).then_some("F8FAFC")
            };
            xml.push_str("<w:tr><w:trPr><w:cantSplit/>");
            if *header {
                xml.push_str("<w:tblHeader/>");
            }
            xml.push_str("</w:trPr>");
            for (c, width) in widths.iter().enumerate() {
                let shd = fill.map_or(String::new(), |f| {
                    format!(r#"<w:shd w:val="clear" w:color="auto" w:fill="{f}"/>"#)
                });
                let empty = r#"<w:p><w:pPr><w:pStyle w:val="Compact"/></w:pPr></w:p>"#;
                let para = cells.get(c).map_or(empty, |cell| cell.0.as_str());
                let _ = write!(
                    xml,
                    r#"<w:tc><w:tcPr><w:tcW w:w="{width}" w:type="dxa"/>{shd}</w:tcPr>{para}</w:tc>"#
                );
            }
            xml.push_str("</w:tr>");
        }
        xml.push_str("</w:tbl>");
        xml
    }
}

// ---------------------------------------------------------------------------------------------
// The parts every document has

fn content_types() -> String {
    let main = "application/vnd.openxmlformats-officedocument.wordprocessingml";
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="svg" ContentType="image/svg+xml"/><Override PartName="/word/document.xml" ContentType="{main}.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="{main}.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="{main}.numbering+xml"/><Override PartName="/word/settings.xml" ContentType="{main}.settings+xml"/><Override PartName="/word/header1.xml" ContentType="{main}.header+xml"/><Override PartName="/word/footer1.xml" ContentType="{main}.footer+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/></Types>"#
    )
}

fn package_rels() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/><Relationship Id="rId3" Type="{REL}/extended-properties" Target="docProps/app.xml"/></Relationships>"#
    )
}

/// The title and author, and no dates: the same commit gives the same bytes (DEV-26).
fn core_props(title: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{}</dc:title><dc:creator>XML Atlas</dc:creator></cp:coreProperties>"#,
        esc(title)
    )
}

fn app_props() -> &'static str {
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>cargo xtask manual-docx</Application></Properties>"#
}

fn settings() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:settings {NS}><w:defaultTabStop w:val="720"/><w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat></w:settings>"#
    )
}

/// The styles: Calibri text, Segoe UI headings in the title page's colours, code on a pale
/// ground, each chapter on a new page.
fn styles() -> String {
    let heading = |id: &str, name: &str, level: u32, extra_ppr: &str, size: u32, color: &str| {
        format!(
            r#"<w:style w:type="paragraph" w:styleId="{id}"><w:name w:val="{name}"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:uiPriority w:val="9"/><w:qFormat/><w:pPr><w:keepNext/><w:keepLines/>{extra_ppr}<w:outlineLvl w:val="{level}"/></w:pPr><w:rPr><w:rFonts w:ascii="Segoe UI" w:hAnsi="Segoe UI" w:cs="Segoe UI"/><w:b/><w:color w:val="{color}"/><w:sz w:val="{size}"/></w:rPr></w:style>"#
        )
    };
    let h1 = heading(
        "Heading1",
        "heading 1",
        0,
        r#"<w:pageBreakBefore/><w:pBdr><w:bottom w:val="single" w:sz="8" w:space="6" w:color="BFDBFE"/></w:pBdr><w:spacing w:before="0" w:after="240"/>"#,
        40,
        NAVY,
    );
    let h2 = heading(
        "Heading2",
        "heading 2",
        1,
        r#"<w:spacing w:before="360" w:after="120"/>"#,
        28,
        TAG,
    );
    let h3 = heading(
        "Heading3",
        "heading 3",
        2,
        r#"<w:spacing w:before="240" w:after="80"/>"#,
        23,
        TAG,
    );
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles {NS}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Calibri" w:cs="Calibri"/><w:color w:val="1E293B"/><w:sz w:val="21"/><w:lang w:val="en-GB"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="120" w:line="264" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>{h1}{h2}{h3}<w:style w:type="paragraph" w:styleId="TOCHeading"><w:name w:val="TOC Heading"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:pPr><w:pageBreakBefore/><w:spacing w:before="0" w:after="240"/></w:pPr><w:rPr><w:rFonts w:ascii="Segoe UI" w:hAnsi="Segoe UI" w:cs="Segoe UI"/><w:b/><w:color w:val="{NAVY}"/><w:sz w:val="40"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="TOC1"><w:name w:val="toc 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:uiPriority w:val="39"/><w:pPr><w:keepNext/><w:tabs><w:tab w:val="right" w:leader="dot" w:pos="{TEXT_W}"/></w:tabs><w:spacing w:before="200" w:after="40"/></w:pPr><w:rPr><w:b/><w:color w:val="{NAVY}"/><w:sz w:val="24"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="TOC2"><w:name w:val="toc 2"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:uiPriority w:val="39"/><w:pPr><w:tabs><w:tab w:val="right" w:leader="dot" w:pos="{TEXT_W}"/></w:tabs><w:spacing w:before="0" w:after="20"/><w:ind w:left="360"/></w:pPr><w:rPr><w:color w:val="334155"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="SourceCode"><w:name w:val="Source Code"/><w:basedOn w:val="Normal"/><w:pPr><w:pBdr><w:top w:val="single" w:sz="4" w:space="4" w:color="E2E8F0"/><w:left w:val="single" w:sz="4" w:space="4" w:color="E2E8F0"/><w:bottom w:val="single" w:sz="4" w:space="4" w:color="E2E8F0"/><w:right w:val="single" w:sz="4" w:space="4" w:color="E2E8F0"/></w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="F8FAFC"/><w:spacing w:before="80" w:after="160" w:line="240" w:lineRule="auto"/></w:pPr><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:cs="Consolas"/><w:color w:val="0F172A"/><w:sz w:val="18"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Compact"><w:name w:val="Compact"/><w:basedOn w:val="Normal"/><w:pPr><w:spacing w:before="20" w:after="20" w:line="240" w:lineRule="auto"/></w:pPr><w:rPr><w:sz w:val="19"/></w:rPr></w:style><w:style w:type="character" w:styleId="VerbatimChar"><w:name w:val="Verbatim Char"/><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:cs="Consolas"/><w:color w:val="0F172A"/><w:sz w:val="19"/><w:shd w:val="clear" w:color="auto" w:fill="F1F5F9"/></w:rPr></w:style><w:style w:type="character" w:styleId="Hyperlink"><w:name w:val="Hyperlink"/><w:rPr><w:color w:val="{TAG}"/><w:u w:val="single"/></w:rPr></w:style></w:styles>"#
    )
}

/// `<xml-atlas:manual>` on the left, the chapter as `<chapter name="…"/>` on the right.
fn header() -> String {
    let runs = format!(
        "{}{}{}{}{}<w:r><w:tab/></w:r>{}{}{}{}{}{}",
        run("<", GREY),
        run("xml-atlas", TAG),
        run(":", GREY),
        run("manual", TAG),
        run(">", GREY),
        run("<", GREY),
        run("chapter", TAG),
        run(" name", ATTR),
        run("=\"", GREY),
        field(r#"STYLEREF "heading 1" \* MERGEFORMAT"#, "Chapter", VALUE),
        run("\"/>", GREY),
    );
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:hdr {NS}>{}</w:hdr>"#,
        bar("bottom", &runs)
    )
}

/// The version and commit on the left, the page as `<page n="3" of="42"/>` on the right.
fn footer(manual: &Manual) -> String {
    let sans = |text: &str, color: &str| {
        format!(
            r#"<w:r><w:rPr><w:color w:val="{color}"/><w:sz w:val="17"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r>"#,
            esc(text)
        )
    };
    let runs = format!(
        "{}{}{}<w:r><w:tab/></w:r>{}{}{}{}{}{}{}{}{}{}",
        sans(&format!("XML Atlas {}", manual.version), "475569"),
        sans("  ·  ", "94A3B8"),
        run(manual.short_commit(), "94A3B8"),
        run("<", GREY),
        run("page", TAG),
        run(" n", ATTR),
        run("=\"", GREY),
        field("PAGE", "1", VALUE),
        run("\"", GREY),
        run(" of", ATTR),
        run("=\"", GREY),
        field("NUMPAGES", "1", VALUE),
        run("\"/>", GREY),
    );
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:ftr {NS}>{}</w:ftr>"#,
        bar("top", &runs)
    )
}

/// A header or footer line: a rule on one side, a tab to the right edge.
fn bar(side: &str, runs: &str) -> String {
    format!(
        r#"<w:p><w:pPr><w:pBdr><w:{side} w:val="single" w:sz="6" w:space="6" w:color="CBD5E1"/></w:pBdr><w:tabs><w:tab w:val="right" w:pos="{TEXT_W}"/></w:tabs><w:spacing w:before="0" w:after="0"/></w:pPr>{runs}</w:p>"#
    )
}

/// A monospaced run in `color`.
fn run(text: &str, color: &str) -> String {
    format!(
        r#"<w:r><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:cs="Consolas"/><w:color w:val="{color}"/><w:sz w:val="17"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r>"#,
        esc(text)
    )
}

/// A Word field, showing `placeholder` until it is updated.
fn field(instruction: &str, placeholder: &str, color: &str) -> String {
    let rpr = format!(
        r#"<w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:cs="Consolas"/><w:color w:val="{color}"/><w:sz w:val="17"/></w:rPr>"#
    );
    format!(
        r#"<w:r>{rpr}<w:fldChar w:fldCharType="begin"/></w:r><w:r>{rpr}<w:instrText xml:space="preserve"> {} </w:instrText></w:r><w:r>{rpr}<w:fldChar w:fldCharType="separate"/></w:r><w:r>{rpr}<w:t>{}</w:t></w:r><w:r>{rpr}<w:fldChar w:fldCharType="end"/></w:r>"#,
        esc(instruction),
        esc(placeholder)
    )
}

// ---------------------------------------------------------------------------------------------
// The title page

/// The title page: an XML document about the manual in an editor window, with the version,
/// the chapters and the commit of this build.
fn title_svg(manual: &Manual) -> String {
    const W: f32 = 642.0;
    const H: f32 = 840.0;
    const MONO: &str = "Consolas, Menlo, monospace";
    const PUNCT: &str = "#94A3B8";
    const NAME: &str = "#60A5FA";
    const KEY: &str = "#C4B5FD";
    const VAL: &str = "#6EE7B7";
    const TEXT: &str = "#E2E8F0";
    const PI: &str = "#FBBF24";
    type Line = (u32, Vec<(&'static str, String)>);

    let tag = |name: &str, attrs: &[(&str, &str)], close: bool| {
        let mut parts = vec![
            (PUNCT, if close { "</" } else { "<" }.to_string()),
            (NAME, name.to_string()),
        ];
        for (k, v) in attrs {
            parts.extend([
                (KEY, format!(" {k}")),
                (PUNCT, "=\"".into()),
                (VAL, v.to_string()),
                (PUNCT, "\"".into()),
            ]);
        }
        parts.push((PUNCT, ">".into()));
        parts
    };
    let element = |name: &str, text: &str| {
        let mut parts = tag(name, &[], false);
        parts.push((TEXT, text.to_string()));
        parts.extend(tag(name, &[], true));
        parts
    };
    let chapters: Vec<&str> = manual
        .chapters
        .iter()
        .skip(1)
        .map(|c| c.title.as_str())
        .collect();
    let count = chapters.len().to_string();
    let mut code: Vec<Line> = vec![
        (
            0,
            vec![
                (PI, "<?".into()),
                (PI, "xml".into()),
                (KEY, " version".into()),
                (PUNCT, "=\"".into()),
                (VAL, "1.0".into()),
                (PUNCT, "\"".into()),
                (KEY, " encoding".into()),
                (PUNCT, "=\"".into()),
                (VAL, "UTF-8".into()),
                (PUNCT, "\"".into()),
                (PI, "?>".into()),
            ],
        ),
        (
            0,
            tag(
                "manual",
                &[("product", "XML Atlas"), ("version", &manual.version)],
                false,
            ),
        ),
        (1, element("audience", "people and coding agents")),
        (1, tag("chapters", &[("count", &count)], false)),
    ];
    code.extend(chapters.iter().map(|t| (2, element("chapter", t))));
    code.extend([
        (1, tag("chapters", &[], true)),
        (1, element("commit", manual.short_commit())),
        (1, element("license", "MIT OR Apache-2.0")),
        (0, tag("manual", &[], true)),
    ]);

    let (char_w, step, top, x0) = (8.8_f32, 23.0_f32, 330.0_f32, 82.0_f32);
    let mut lines = String::new();
    for (i, (indent, parts)) in code.iter().enumerate() {
        let y = top + i as f32 * step;
        let _ = write!(
            lines,
            r##"<text x="64" y="{y}" text-anchor="end" fill="#475569" font-size="13">{}</text>"##,
            i + 1
        );
        let _ = write!(
            lines,
            r#"<text x="{:.1}" y="{y}">"#,
            x0 + *indent as f32 * 2.0 * char_w
        );
        for (color, text) in parts {
            let _ = write!(lines, r#"<tspan fill="{color}">{}</tspan>"#, esc(text));
        }
        lines.push_str("</text>");
    }
    let guide = |level: f32, from: usize, to: usize| {
        let x = x0 + level * 2.0 * char_w + 3.0;
        format!(
            r##"<line x1="{x:.1}" y1="{}" x2="{x:.1}" y2="{}" stroke="#1F2937" stroke-width="1.2"/>"##,
            top + from as f32 * step - 15.0,
            top + to as f32 * step + 6.0
        )
    };
    let guides = guide(0.0, 2, code.len() - 2) + &guide(1.0, 4, 3 + chapters.len());
    let panel_h = 70.0 + code.len() as f32 * step;
    let repo = REPOSITORY.trim_start_matches("https://");
    let version = esc(&manual.version);
    let commit = manual.short_commit();
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}" font-family="Segoe UI, Helvetica, Arial, sans-serif">
<rect width="{W}" height="{H}" rx="16" fill="#0F172A"/>
<text x="{}" y="236" text-anchor="end" font-family="{MONO}" font-size="190" font-weight="bold" fill="#16213A">&lt;/&gt;</text>
<text x="36" y="80" font-family="{MONO}" font-size="15" fill="#FBBF24">&lt;?xml-atlas manual?&gt;</text>
<text x="34" y="152" font-size="58" font-weight="bold" fill="#F8FAFC">XML Atlas</text>
<text x="36" y="198" font-size="28" fill="#93C5FD">Developer manual</text>
<text x="36" y="230" font-size="15" fill="#94A3B8">{SUBTITLE}</text>
<rect x="36" y="262" width="{}" height="{panel_h}" rx="12" fill="#111827" stroke="#334155" stroke-width="1.2"/>
<path d="M36 296 V274 a12 12 0 0 1 12 -12 H{} a12 12 0 0 1 12 12 V296 Z" fill="#1F2937"/>
<circle cx="58" cy="279" r="5.5" fill="#EF4444"/><circle cx="78" cy="279" r="5.5" fill="#F59E0B"/><circle cx="98" cy="279" r="5.5" fill="#10B981"/>
<text x="{}" y="284" text-anchor="middle" font-size="13" fill="#94A3B8">manual.xml</text>
{guides}
<g font-family="{MONO}" font-size="16">{lines}</g>
<line x1="36" y1="{}" x2="{}" y2="{}" stroke="#1E293B" stroke-width="1.2"/>
<text x="36" y="{}" font-size="14" fill="#94A3B8">{repo}</text>
<text x="{}" y="{}" text-anchor="end" font-size="14" fill="#CBD5E1">Version {version} · {commit}</text>
</svg>
"##,
        W - 28.0,
        W - 72.0,
        W - 48.0,
        W / 2.0,
        H - 74.0,
        W - 36.0,
        H - 74.0,
        H - 42.0,
        W - 36.0,
        H - 42.0,
    )
}

// ---------------------------------------------------------------------------------------------
// Helpers

/// The installed fonts, for the text of the pictures' PNG copies.
fn system_fonts() -> Arc<usvg::fontdb::Database> {
    let mut db = usvg::fontdb::Database::new();
    db.load_system_fonts();
    Arc::new(db)
}

/// The files written into a zip, in order, all dated 1980-01-01 so that the bytes depend on
/// the content alone (DEV-26).
fn package(parts: Vec<(String, Vec<u8>)>) -> anyhow::Result<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    for (name, bytes) in parts {
        zip.start_file(name, options)?;
        zip.write_all(&bytes)?;
    }
    Ok(zip.finish()?.into_inner())
}

/// The targets of the `[text](target)` links of a Markdown text.
fn link_targets(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("](") {
        rest = &rest[at + 2..];
        let Some(end) = rest.find(')') else { break };
        found.push(rest[..end].to_string());
        rest = &rest[end..];
    }
    found
}

/// The id of a heading: the chapter's for its title, the chapter's and GitHub's anchor for
/// the others, so that `chapter.md#anchor` links find them. A repeated anchor gets `-1`,
/// `-2`, as on GitHub.
fn heading_id(
    chapter: &Chapter,
    level: u32,
    text: &str,
    seen: &mut HashMap<String, u32>,
) -> String {
    if level == 1 {
        return chapter_id(&chapter.file);
    }
    let base = slug(text);
    let n = seen.entry(base.clone()).or_insert(0);
    let anchor = if *n == 0 { base } else { format!("{base}-{n}") };
    *n += 1;
    format!("{}--{anchor}", chapter_id(&chapter.file))
}

/// GitHub's anchor of a heading: lower case, spaces as `-`, punctuation other than `-` and
/// `_` left out. The link check (`xtask/tests/manual_links.rs`) makes them the same way.
fn slug(text: &str) -> String {
    text.trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

fn chapter_id(file: &str) -> String {
    file.trim_end_matches(".md").to_lowercase()
}

/// A Word bookmark name for a heading id: Word allows 40 characters, so it is a hash, the
/// same in every build and in every document of `--split`.
fn bookmark_name(id: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in id.bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("_m{hash:016x}")
}

fn docx_name(file: &str) -> String {
    format!("{}.docx", file.trim_end_matches(".md"))
}

/// `path` with `.` and `..` resolved; `None` when it leaves the repository.
fn normalize(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

fn heading_level(level: HeadingLevel) -> u32 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

fn line_of(text: &str, offset: usize) -> usize {
    text[..offset.min(text.len())].matches('\n').count() + 1
}

fn describe(event: &Event) -> String {
    match event {
        Event::Html(_) | Event::InlineHtml(_) => "HTML".into(),
        Event::Rule => "a horizontal rule".into(),
        Event::TaskListMarker(_) => "a task list".into(),
        Event::FootnoteReference(_) => "a footnote".into(),
        other => format!("{other:?}"),
    }
}

fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn manual() -> Manual {
        Manual::read(&repo()).unwrap()
    }

    fn manual_of(markdown: &str) -> Manual {
        Manual {
            root: repo(),
            version: "1.2.3".into(),
            commit: "0123456789abcdef0123456789abcdef01234567".into(),
            chapters: vec![Chapter {
                file: "README.md".into(),
                title: "Test".into(),
                markdown: markdown.into(),
            }],
        }
    }

    fn parts(docx: &[u8]) -> HashMap<String, Vec<u8>> {
        let mut zip = zip::ZipArchive::new(Cursor::new(docx)).unwrap();
        (0..zip.len())
            .map(|i| {
                let mut f = zip.by_index(i).unwrap();
                let mut bytes = Vec::new();
                std::io::Read::read_to_end(&mut f, &mut bytes).unwrap();
                (f.name().unwrap().to_string(), bytes)
            })
            .collect()
    }

    fn document(docx: &[u8]) -> String {
        String::from_utf8(parts(docx)["word/document.xml"].clone()).unwrap()
    }

    fn well_formed(name: &str, xml: &[u8]) {
        let mut reader = quick_xml::Reader::from_reader(xml);
        let mut buf = Vec::new();
        let mut depth = 0i32;
        loop {
            match reader.read_event_into(&mut buf) {
                Ok(quick_xml::events::Event::Start(_)) => depth += 1,
                Ok(quick_xml::events::Event::End(_)) => depth -= 1,
                Ok(quick_xml::events::Event::Eof) => break,
                Ok(_) => {}
                Err(e) => panic!("{name}: {e}"),
            }
            buf.clear();
        }
        assert_eq!(depth, 0, "{name}: unclosed elements");
    }

    /// DEV-21, DEV-23, DEV-24, DEV-26: the whole manual converts; every part is well-formed
    /// XML; every link inside it has its heading; each picture has its PNG copy; and the
    /// same commit gives the same bytes.
    #[test]
    fn the_manual_converts_the_same_every_time() {
        let manual = manual();
        let all: Vec<&Chapter> = manual.chapters.iter().collect();
        let fonts = system_fonts();
        let a = build(&manual, &all, Layout::Single, fonts.clone()).unwrap();
        let b = build(&manual, &all, Layout::Single, fonts).unwrap();
        assert!(a == b, "two builds of one commit differ");

        let parts = parts(&a);
        for (name, bytes) in &parts {
            if name.ends_with(".xml") || name.ends_with(".rels") {
                well_formed(name, bytes);
            }
        }
        let doc = document(&a);
        let anchors: Vec<&str> = doc
            .split(r#"w:anchor=""#)
            .skip(1)
            .map(|s| &s[..s.find('"').unwrap()])
            .collect();
        assert!(anchors.len() > 60, "contents and links: {}", anchors.len());
        for anchor in anchors {
            assert!(
                doc.contains(&format!(r#"w:name="{anchor}""#)),
                "no heading for {anchor}"
            );
        }
        let svgs = parts.keys().filter(|n| n.ends_with(".svg")).count();
        let pngs = parts.keys().filter(|n| n.ends_with(".png")).count();
        assert_eq!(
            (svgs, pngs),
            (3, 3),
            "the title page and the two diagrams, each twice"
        );
        assert!(doc.contains("<w:titlePg/>"));
    }

    /// DEV-21: with `--split`, each chapter is a document; a link to another chapter goes
    /// to that chapter's file.
    #[test]
    fn split_documents_link_to_each_other() {
        let manual = manual();
        let readme = &manual.chapters[0];
        let docx = build(&manual, &[readme], Layout::Split, system_fonts()).unwrap();
        let parts = parts(&docx);
        let rels = String::from_utf8(parts["word/_rels/document.xml.rels"].clone()).unwrap();
        assert!(rels.contains(r#"Target="getting-started.docx" TargetMode="External""#));
        assert!(!document(&docx).contains("<w:titlePg/>"));
    }

    #[test]
    fn links_to_repository_files_go_to_github_at_the_commit() {
        let m = manual_of(
            "# Test\n\nSee [the rules](../../AGENTS.md) and [rule 2](../spec/text.md#rules).\n",
        );
        let docx = build(&m, &[&m.chapters[0]], Layout::Single, system_fonts()).unwrap();
        let rels = String::from_utf8(parts(&docx)["word/_rels/document.xml.rels"].clone()).unwrap();
        assert!(rels.contains(&format!("{REPOSITORY}/blob/{}/AGENTS.md", m.commit)));
        assert!(rels.contains(&format!(
            "{REPOSITORY}/blob/{}/docs/spec/text.md#rules",
            m.commit
        )));
    }

    /// Numbered lists each start at their own first number; the second block of an item is
    /// indented under it, not numbered.
    #[test]
    fn each_numbered_list_starts_again() {
        let m = manual_of(
            "# Test\n\n1. One\n\n   ```\n   code\n   ```\n2. Two\n\nText\n\n3. Three\n4. Four\n",
        );
        let docx = build(&m, &[&m.chapters[0]], Layout::Single, system_fonts()).unwrap();
        let numbering = String::from_utf8(parts(&docx)["word/numbering.xml"].clone()).unwrap();
        assert!(numbering.contains(r#"<w:num w:numId="1"><w:abstractNumId w:val="1"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="1"/>"#));
        assert!(numbering.contains(r#"<w:num w:numId="2"><w:abstractNumId w:val="1"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="3"/>"#));
        let doc = document(&docx);
        assert!(doc.contains(&format!(
            r#"<w:pStyle w:val="SourceCode"/><w:ind w:left="{LIST_INDENT}"/>"#
        )));
    }

    /// DEV-23: a table's header row repeats on each page.
    #[test]
    fn table_header_rows_repeat() {
        let m = manual_of("# Test\n\n| A | B |\n|---|--:|\n| `x` | **y** |\n");
        let doc = document(&build(&m, &[&m.chapters[0]], Layout::Single, system_fonts()).unwrap());
        assert!(doc.contains("<w:tblHeader/>"));
        assert!(doc.contains(r#"<w:rStyle w:val="VerbatimChar"/>"#));
        assert!(doc.contains(r#"<w:jc w:val="right"/>"#));
    }

    /// DEV-25: what the converter does not know stops the build with the file and line.
    #[test]
    fn unsupported_markdown_is_refused_with_its_place() {
        for (markdown, what) in [
            ("# Test\n\nText\n\n<div>x</div>\n", "HTML"),
            ("# Test\n\n> quoted\n", "BlockQuote"),
            ("# Test\n\n---\n", "horizontal rule"),
        ] {
            let m = manual_of(markdown);
            let e = build(&m, &[&m.chapters[0]], Layout::Single, system_fonts())
                .unwrap_err()
                .to_string();
            assert!(
                e.contains("docs/development/README.md:") && e.contains(what),
                "{e}"
            );
        }
    }

    #[test]
    fn a_link_to_a_missing_heading_is_refused() {
        let m = manual_of("# Test\n\nSee [nothing](#nothing).\n");
        let e = build(&m, &[&m.chapters[0]], Layout::Single, system_fonts())
            .unwrap_err()
            .to_string();
        assert!(e.contains("README.md:3") && e.contains("no heading"), "{e}");
    }

    #[test]
    fn headings_get_the_anchors_github_gives_them() {
        let mut seen = HashMap::new();
        let ch = Chapter {
            file: "recipes.md".into(),
            title: String::new(),
            markdown: String::new(),
        };
        assert_eq!(
            heading_id(&ch, 2, "A new or changed text in the window", &mut seen),
            "recipes--a-new-or-changed-text-in-the-window"
        );
        assert_eq!(heading_id(&ch, 3, "Test", &mut seen), "recipes--test");
        assert_eq!(heading_id(&ch, 3, "Test", &mut seen), "recipes--test-1");
        assert_eq!(
            normalize("docs/development/../../AGENTS.md").as_deref(),
            Some("AGENTS.md")
        );
        assert_eq!(normalize("../x"), None);
    }
}
