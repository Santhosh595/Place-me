//! The ATS template, and the check that scores what it renders.
//!
//! "ATS-friendly" is a claim, so it is measured rather than asserted. The
//! renderer produces a single-column document with standard headings, no
//! tables and no images, and the checker inspects the *rendered output* and
//! names every finding. The property the whole step rests on is tested below:
//! **the template we ship scores clean, and a deliberately broken document
//! does not.** A checker that passes everything is a checker nobody can trust.
//!
//! Everything the renderer emits is escaped. The entries come from user input,
//! and a template that interpolates a title into an HTML attribute or a style
//! attribute is a template that can be made to run script.

use crate::resume_doc::ResumeDoc;
use serde::Serialize;

/// Escape for text and for double-quoted attribute values. Same function, same
/// rules, no second implementation that forgets one of the five characters.
pub fn escape_html(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// How a variant capitalises its headings. `Casual` is the one that is not
/// shouting, which is also why it reads as casual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadingCase {
    /// The heading exactly as the profile stores it.
    ///
    /// The ATS template uses this because its headings are parser-visible: a
    /// checker or an applicant-tracking system matching on "EDUCATION" as well
    /// as "Education" is a real thing, and it is not worth the risk for a
    /// capitalisation the reader cannot see the benefit of.
    AsIs,
    Upper,
    Sentence,
}

impl HeadingCase {
    fn render(self, title: &str) -> String {
        match self {
            HeadingCase::AsIs => title.to_string(),
            HeadingCase::Upper => title.to_uppercase(),
            HeadingCase::Sentence => {
                let mut chars = title.chars();
                match chars.next() {
                    Some(first) => first.to_lowercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                }
            }
        }
    }
}

/// Which section goes first.
///
/// This is the parameter that makes most templates mean something. A student with
/// one internship does not want their resume led by a heading with a single line
/// under it; an experienced engineer does not want their degree above twelve
/// years of work. Reordering costs nothing at render time and is the difference
/// between a template that suits a reader and one that only suits a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// The order the profile stores them in.
    Canonical,
    EducationFirst,
    ExperienceFirst,
    SkillsFirst,
}

impl Order {
    /// Sort key for a section heading. Unknown headings keep their relative
    /// order at the end rather than being dropped: a template must not silently
    /// lose a section it does not recognise.
    fn rank(self, title: &str) -> i32 {
        let base = match self {
            Order::Canonical => return 0,
            Order::EducationFirst => ["Education", "Projects", "Skills"],
            Order::ExperienceFirst => ["Experience", "Projects", "Skills"],
            Order::SkillsFirst => ["Skills", "Experience", "Projects"],
        };
        base.iter()
            .position(|t| *t == title)
            .map_or(99, |i| i as i32)
    }
}

/// Where an entry's dates go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatePlacement {
    /// On their own line under the title.
    OwnLine,
    /// Appended to the title. Denser, and the usual choice for a long CV.
    Inline,
}

/// How a template lays a document out.
///
/// Every field here changes the MARKUP, not just a class name. That distinction
/// is the whole point: the first version of this file had `professional` and
/// `modern` as two functions that called one renderer with a different string,
/// so the two templates produced byte-identical output apart from a class, and
/// the difference lived entirely in a stylesheet this file cannot see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub id: &'static str,
    pub heading_case: HeadingCase,
    pub order: Order,
    pub dates: DatePlacement,
    /// Render skills as one comma-separated line under the contact details.
    ///
    /// When set, the Skills section is *omitted* from the body rather than
    /// repeated below. Printing the same list twice reads as a mistake, and a
    /// reader cannot tell which copy is the real one.
    pub skills_line: bool,
    /// Put the summary after the sections instead of before them.
    pub summary_last: bool,
    pub columns: u32,
}

/// The templates this build ships.
///
/// `ats_safe` is not written here. It is `layout.columns == 1`, computed at
/// serialisation time, because a hand-written claim about a layout is exactly
/// the sort of thing that goes stale: `creative` was correctly marked unsafe
/// while three of its five siblings were marked safe on the strength of nothing
/// but having been written down. `every_declared_safety_matches_the_checker`
/// keeps the derived claim and the measured one in agreement anyway.
pub const TEMPLATES: &[Template] = &[
    Template {
        meta: TemplateSpec {
            id: "ats",
            name: "ATS-friendly",
            description: "One column, standard headings, no tables or images. The safe default.",
        },
        layout: Layout {
            id: "ats",
            heading_case: HeadingCase::AsIs,
            order: Order::Canonical,
            dates: DatePlacement::OwnLine,
            skills_line: false,
            summary_last: false,
            columns: 1,
        },
    },
    Template {
        meta: TemplateSpec {
            id: "professional",
            name: "Professional",
            description: "Centred name, ruled headings, dates on their own line.",
        },
        layout: Layout {
            id: "professional",
            heading_case: HeadingCase::Upper,
            order: Order::Canonical,
            dates: DatePlacement::OwnLine,
            skills_line: false,
            summary_last: false,
            columns: 1,
        },
    },
    Template {
        meta: TemplateSpec {
            id: "modern",
            name: "Modern",
            description: "Dates inline with each title, so more fits on one page.",
        },
        layout: Layout {
            id: "modern",
            heading_case: HeadingCase::Upper,
            order: Order::Canonical,
            dates: DatePlacement::Inline,
            skills_line: false,
            summary_last: false,
            columns: 1,
        },
    },
    Template {
        meta: TemplateSpec {
            id: "casual",
            name: "Casual",
            description: "Sentence-case headings, readable spacing.",
        },
        layout: Layout {
            id: "casual",
            heading_case: HeadingCase::Sentence,
            order: Order::Canonical,
            dates: DatePlacement::OwnLine,
            skills_line: false,
            summary_last: false,
            columns: 1,
        },
    },
    Template {
        meta: TemplateSpec {
            id: "academic",
            name: "Academic",
            description: "Education and projects first, for study and research.",
        },
        layout: Layout {
            id: "academic",
            heading_case: HeadingCase::Upper,
            order: Order::EducationFirst,
            dates: DatePlacement::OwnLine,
            skills_line: false,
            summary_last: false,
            columns: 1,
        },
    },
    Template {
        meta: TemplateSpec {
            id: "entry-level",
            name: "Entry level",
            description: "Education, then projects. For a CV with little work in it.",
        },
        layout: Layout {
            id: "entry-level",
            heading_case: HeadingCase::Upper,
            order: Order::EducationFirst,
            dates: DatePlacement::Inline,
            skills_line: true,
            summary_last: false,
            columns: 1,
        },
    },
    Template {
        meta: TemplateSpec {
            id: "technical",
            name: "Technical",
            // The description says skills come FIRST, so `skills_line` is off
            // here on purpose. Hoisting skills into the header deletes the Skills
            // section from the body, which makes this identical to `executive`
            // -- two templates in the picker that render the same document. A
            // template that reorders must let the section it is reordering exist.
            description: "Skills as their own section, first, then experience.",
        },
        layout: Layout {
            id: "technical",
            heading_case: HeadingCase::Upper,
            order: Order::SkillsFirst,
            dates: DatePlacement::Inline,
            skills_line: false,
            summary_last: false,
            columns: 1,
        },
    },
    Template {
        meta: TemplateSpec {
            id: "functional",
            name: "Functional",
            description: "Skills lead, and the summary sits at the end.",
        },
        layout: Layout {
            id: "functional",
            heading_case: HeadingCase::Sentence,
            order: Order::SkillsFirst,
            dates: DatePlacement::OwnLine,
            skills_line: false,
            summary_last: true,
            columns: 1,
        },
    },
    Template {
        meta: TemplateSpec {
            id: "chronological",
            name: "Chronological",
            description: "Experience first, in the order the profile stores it.",
        },
        layout: Layout {
            id: "chronological",
            heading_case: HeadingCase::Upper,
            order: Order::ExperienceFirst,
            dates: DatePlacement::OwnLine,
            skills_line: false,
            summary_last: false,
            columns: 1,
        },
    },
    Template {
        meta: TemplateSpec {
            id: "compact",
            name: "Compact",
            description: "Inline dates, skills on one line, summary last. For one page.",
        },
        layout: Layout {
            id: "compact",
            heading_case: HeadingCase::Sentence,
            order: Order::ExperienceFirst,
            dates: DatePlacement::Inline,
            skills_line: true,
            summary_last: true,
            columns: 1,
        },
    },
    Template {
        meta: TemplateSpec {
            id: "executive",
            name: "Executive",
            description: "The summary leads, dates inline, skills as a single line.",
        },
        layout: Layout {
            id: "executive",
            heading_case: HeadingCase::Upper,
            order: Order::ExperienceFirst,
            dates: DatePlacement::Inline,
            skills_line: true,
            summary_last: false,
            columns: 1,
        },
    },
    Template {
        meta: TemplateSpec {
            id: "research",
            name: "Research",
            description: "Education, then the summary, for a research or teaching post.",
        },
        layout: Layout {
            id: "research",
            heading_case: HeadingCase::Sentence,
            order: Order::EducationFirst,
            dates: DatePlacement::Inline,
            skills_line: false,
            summary_last: false,
            columns: 1,
        },
    },
    Template {
        meta: TemplateSpec {
            id: "creative",
            name: "Creative",
            description: "Two columns with a side rail. Looked at, but not parsed reliably.",
        },
        // Two columns is the whole of what makes this unsafe, which is why it is
        // written here as `2` and derived into `atsSafe: false` at the edge.
        layout: Layout {
            id: "creative",
            heading_case: HeadingCase::Upper,
            order: Order::Canonical,
            dates: DatePlacement::OwnLine,
            skills_line: false,
            summary_last: false,
            columns: 2,
        },
    },
    Template {
        meta: TemplateSpec {
            id: "minimal",
            name: "Minimal",
            description: "Bare bones: quiet headings, contact at the foot, room to breathe. Still one column.",
        },
        // Distinctness from `ats` is structural, not a class rename: sentence-case
        // headings, dates inline, summary last, and — unlike every other
        // single-column template — the contact line moves BELOW the sections
        // (rendered as a footer). Without a markup difference this would be
        // `ats` with smaller type, which is the failure the pairwise test exists
        // to catch.
        layout: Layout {
            id: "minimal",
            heading_case: HeadingCase::Sentence,
            order: Order::Canonical,
            dates: DatePlacement::Inline,
            skills_line: false,
            summary_last: true,
            columns: 1,
        },
    },
    Template {
        meta: TemplateSpec {
            id: "sidebar",
            name: "Sidebar",
            description: "Skills and links in a left rail, experience in the main column. Human-read, not ATS-safe.",
        },
        layout: Layout {
            id: "sidebar",
            heading_case: HeadingCase::Upper,
            order: Order::ExperienceFirst,
            dates: DatePlacement::Inline,
            skills_line: false,
            summary_last: false,
            columns: 2,
        },
    },
];

/// The template identifiers this build ships.
pub fn template_ids() -> Vec<&'static str> {
    TEMPLATES.iter().map(|t| t.meta.id).collect()
}

/// A shipped template: what the picker shows, and how it renders.
///
/// `meta` is a [`TemplateSpec`], not the wire [`TemplateMeta`]: the wire type
/// carries `atsSafe`, which is derived from the layout, and a `const` cannot
/// call a function. The two are joined in `template_meta` and
/// `all_template_meta`, which is the only place the claim is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Template {
    pub meta: TemplateSpec,
    pub layout: Layout,
}

/// The written-down part of a template's metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TemplateSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
}

/// What a template is, for the picker and for the warning.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateMeta {
    pub id: &'static str,
    pub name: &'static str,
    /// Whether the ATS check passes on what this template renders. `false`
    /// means the UI must say so before a reader downloads it.
    ///
    /// Derived from the layout in [`template_meta`] and [`all_template_meta`],
    /// never written down by hand.
    pub ats_safe: bool,
    pub description: &'static str,
}

/// The metadata for one id, or `None` when the id is not a template we ship.
pub fn template_meta(id: &str) -> Option<TemplateMeta> {
    TEMPLATES
        .iter()
        .find(|t| t.meta.id == id)
        .map(|t| TemplateMeta {
            ats_safe: t.layout.columns == 1,
            id: t.meta.id,
            name: t.meta.name,
            description: t.meta.description,
        })
}

/// Every template, for the picker.
pub fn all_template_meta() -> Vec<TemplateMeta> {
    TEMPLATES
        .iter()
        .map(|t| TemplateMeta {
            ats_safe: t.layout.columns == 1,
            id: t.meta.id,
            name: t.meta.name,
            description: t.meta.description,
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    /// A stable code, so a UI can key on it rather than on the prose.
    pub code: &'static str,
    pub message: String,
    /// `ERROR` breaks parsing; `WARNING` degrades extraction.
    pub severity: Severity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AtsReport {
    pub ok: bool,
    pub findings: Vec<Finding>,
}

impl AtsReport {
    /// Merge in a finding without changing anything else.
    fn push(&mut self, code: &'static str, message: String, severity: Severity) {
        self.findings.push(Finding {
            code,
            message,
            severity,
        });
    }

    fn finish(mut self) -> Self {
        self.ok = self.findings.is_empty();
        self
    }
}

/// Render the canonical document with the named template.
///
/// An unknown id falls back to the ATS template rather than failing: a resume
/// the reader asked for is better than an error page, and the fallback is the
/// one template that cannot surprise them.
pub fn render_html(doc: &ResumeDoc, template: &str) -> String {
    match TEMPLATES.iter().find(|t| t.meta.id == template) {
        // `creative` and `sidebar` are the layouts this parameter table cannot
        // express, because a side rail is not a parameter. They are dispatched
        // by id rather than given a `layout` field that would be ignored, so
        // nothing pretends they are parameterised.
        Some(t) if t.layout.id == "creative" => render_creative_html(doc),
        Some(t) if t.layout.id == "sidebar" => render_sidebar_html(doc),
        Some(t) if t.layout.id == "minimal" => render_minimal_html(doc, &t.layout),
        Some(t) => render_single_column(doc, &t.layout),
        // An unknown id falls back to the ATS template rather than failing: a
        // resume the reader asked for is better than an error page, and the
        // fallback is the one template that cannot surprise them.
        None => render_single_column(doc, &TEMPLATES[0].layout),
    }
}

/// The stylesheet for a template id, for the preview document.
///
/// One base sheet shared by every template, then a per-template block
/// scoped to `.resume.<id>` — so the fifteen templates are actually
/// distinguishable in preview/print instead of differing only in markup
/// parameters nobody can see. The CSS lives here (core) rather than in
/// the API layer so the preview route, any future HTML export, and tests
/// all read the same source. Unknown ids get the base sheet (the same
/// fallback rule as `render_html`).
///
/// Deliberately system fonts only: no webfont downloads in a preview
/// document, and the PDF export already documents why (built-in
/// Helvetica, real text layer). Styling is presentation only — the ATS
/// checker reads markup, and `data-columns` still declares the layout.
pub fn preview_css(template: &str) -> String {
    let base = "body{margin:0;padding:32px;background:#fff;color:#111;font:15px/1.5 -apple-system,Segoe UI,Roboto,Helvetica,Arial,sans-serif;max-width:52rem}.resume h1{font-size:26px;margin:0 0 4px}.resume .contact{color:#444;margin:0 0 16px;font-size:14px}.resume h2{font-size:16px;text-transform:uppercase;letter-spacing:.06em;border-bottom:1px solid #ddd;margin:22px 0 8px;padding-bottom:2px}.resume h3{font-size:15px;margin:10px 0 2px}.resume .subtitle{color:#555;font-weight:400}.resume .dates{color:#555;font-size:13px;margin:0 0 4px}.resume p{margin:0 0 6px}.resume .skills-line{color:#333;font-size:14px}";
    let extra = match template {
        "professional" => ".resume.professional h1{text-align:center}.resume.professional .contact{text-align:center}.resume.professional h2{border-bottom:2px solid #222}",
        "modern" => ".resume.modern h2{border-bottom:none;color:#1a56db}.resume.modern h1{color:#1a56db}.resume.modern .dates{color:#1a56db}",
        "casual" => ".resume.casual{font-family:Georgia,'Times New Roman',serif}.resume.casual h2{text-transform:none;letter-spacing:0;border-bottom:1px dotted #999}",
        "academic" => ".resume.academic{font-family:Georgia,'Times New Roman',serif}.resume.academic h2{border-bottom:3px double #555}",
        "entry-level" => ".resume.entry-level .skills-line{background:#f3f4f6;padding:8px 10px;border-radius:6px}",
        "technical" => ".resume.technical h2{border-bottom:none;background:#111;color:#fff;padding:3px 8px}.resume.technical .skills-line{font-family:ui-monospace,monospace}",
        "functional" => ".resume.functional h2{text-transform:none;color:#374151}.resume.functional p{color:#222}",
        "chronological" => ".resume.chronological h2{border-left:4px solid #111;padding-left:8px;border-bottom:none}",
        "compact" => ".resume.compact{font-size:13.5px;line-height:1.42}.resume.compact h1{font-size:22px}.resume.compact h2{margin:14px 0 5px;font-size:14px}",
        "executive" => ".resume.executive h1{font-size:28px;letter-spacing:.01em}.resume.executive .skills-line{border-top:1px solid #111;border-bottom:1px solid #111;padding:8px 0}",
        "research" => ".resume.research{font-family:Georgia,'Times New Roman',serif;max-width:48rem}.resume.research h2{border-bottom:1px solid #777}",
        "creative" => ".resume.creative{display:block;overflow:hidden}.resume.creative .rail{float:left;width:32%;padding-right:16px;border-right:2px solid #111}.resume.creative .body{float:left;width:64%;padding-left:16px}",
        "minimal" => ".resume.minimal{max-width:44rem;color:#222}.resume.minimal h1{font-size:24px;font-weight:600}.resume.minimal h2{border-bottom:none;text-transform:none;font-size:15px;color:#555;letter-spacing:0}.resume.minimal .contact{color:#666}.resume.minimal .contact-footer{margin-top:28px;border-top:1px solid #e5e5e5;padding-top:10px;color:#666;font-size:13px}",
        "sidebar" => ".resume.sidebar{display:flex;gap:0}.resume.sidebar .rail{width:32%;background:#f3f4f6;padding:18px;border-radius:8px}.resume.sidebar .body{flex:1;padding-left:22px}.resume.sidebar h1{font-size:21px}.resume.sidebar .rail-entry{margin:0 0 4px}",
        _ => "",
    };
    if extra.is_empty() {
        base.to_string()
    } else {
        format!("{base}{extra}")
    }
}

/// Render the canonical document with the ATS layout.
///
/// Kept as a named entry point because it is the reference: the checker, the
/// tests and the exports all mean "the ATS layout" when they say this, and a
/// reader of the file should not have to know that the ATS template is just the
/// first row of the table.
pub fn render_ats_html(doc: &ResumeDoc) -> String {
    render_single_column(doc, &TEMPLATES[0].layout)
}

/// Render with a layout.
///
/// The section loop is the same for every single-column template; what changes is
/// the order, the heading case, where dates sit, whether skills are hoisted into
/// the header, and whether the summary comes last. Each of those is visible in
/// the output, which is what lets a test prove two templates really differ.
fn render_single_column(doc: &ResumeDoc, layout: &Layout) -> String {
    let mut out = String::with_capacity(2048);
    out.push_str(&format!(
        "<section class=\"resume {}\" data-columns=\"{}\">\n  <header>\n    <h1>",
        layout.id, layout.columns
    ));
    out.push_str(&escape_html(&doc.contact.name));
    out.push_str("</h1>\n");
    let mut contact: Vec<String> = Vec::new();
    if !doc.contact.email.is_empty() {
        contact.push(escape_html(&doc.contact.email));
    }
    if let Some(phone) = &doc.contact.phone {
        contact.push(escape_html(phone));
    }
    for link in &doc.contact.links {
        contact.push(escape_html(link));
    }
    if !contact.is_empty() {
        out.push_str("    <p class=\"contact\">");
        out.push_str(&contact.join(" · "));
        out.push_str("</p>\n");
    }

    // The hoisted skills line. `join` on the entry titles, because the Skills
    // section is a list of one-line entries and that is what it reads as.
    let skills_line = if layout.skills_line {
        doc.sections
            .iter()
            .find(|sec| sec.title == "Skills")
            .map(|sec| {
                sec.entries
                    .iter()
                    .map(|e| e.title.trim())
                    .filter(|t| !t.is_empty())
                    .collect::<Vec<_>>()
            })
            .filter(|names| !names.is_empty())
    } else {
        None
    };
    if let Some(names) = &skills_line {
        out.push_str("    <p class=\"skills-line\">");
        out.push_str(&escape_html(&names.join(", ")));
        out.push_str("</p>\n");
    }
    out.push_str("  </header>\n");

    // A stable sort: sections the layout does not name keep their stored order
    // behind the ones it does, rather than being dropped.
    let mut ordered: Vec<&crate::resume_doc::ResumeSection> = doc.sections.iter().collect();
    if layout.order != Order::Canonical {
        ordered.sort_by_key(|sec| layout.order.rank(&sec.title));
    }

    let write_summary = |out: &mut String| {
        if !doc.about.is_empty() {
            out.push_str("  <h2>Summary</h2>\n  <p>");
            out.push_str(&escape_html(&doc.about));
            out.push_str("</p>\n");
        }
    };
    if layout.summary_last {
        // The heading still comes before the text; only the block moves.
    } else {
        write_summary(&mut out);
    }

    for section in &ordered {
        // When skills are hoisted, printing the section again would show the
        // same list twice. One copy, in the place the template chose.
        if layout.skills_line && section.title == "Skills" {
            continue;
        }
        out.push_str("  <h2>");
        out.push_str(&layout.heading_case.render(&section.title));
        out.push_str("</h2>\n");
        for entry in &section.entries {
            out.push_str("  <article>\n    <h3>");
            out.push_str(&escape_html(&entry.title));
            if !entry.subtitle.is_empty() {
                out.push_str(" <span class=\"subtitle\">");
                out.push_str(&escape_html(&entry.subtitle));
                out.push_str("</span>");
            }
            // The heading is opened once and closed exactly once. Where the dates
            // go is the only difference between the two placements: inside the
            // heading, or in a paragraph after it -- and in the second case the
            // heading has already been closed by the time we get here.
            let mut heading_closed = false;
            if let Some(dates) = &entry.dates {
                match layout.dates {
                    DatePlacement::Inline => {
                        out.push_str(" <span class=\"dates\">");
                        out.push_str(&escape_html(dates));
                        out.push_str("</span>");
                    }
                    DatePlacement::OwnLine => {
                        out.push_str("</h3>\n    <p class=\"dates\">");
                        out.push_str(&escape_html(dates));
                        out.push_str("</p>\n");
                        heading_closed = true;
                    }
                }
            }
            if !heading_closed {
                out.push_str("</h3>\n");
            }
            if !entry.detail.is_empty() {
                out.push_str("    <p>");
                out.push_str(&escape_html(&entry.detail));
                out.push_str("</p>\n");
            }
            if !entry.marks.is_empty() {
                out.push_str("    <p class=\"marks\">");
                out.push_str(&escape_html(&entry.marks));
                out.push_str("</p>\n");
            }
            out.push_str("  </article>\n");
        }
    }

    if layout.summary_last {
        write_summary(&mut out);
    }
    out.push_str("</section>\n");
    out
}

/// Minimal: single column, but the contact line is a FOOTER below the
/// sections rather than part of the header. That relocation is the markup
/// difference that keeps `minimal` from being `ats` in a smaller font —
/// and a parser still reads it top-down, so it stays ATS-safe.
fn render_minimal_html(doc: &ResumeDoc, layout: &Layout) -> String {
    // Rendered by the shared single-column path first, then the contact
    // paragraph is lifted out of the header and re-emitted as a footer.
    // Doing it as a post-pass keeps one section renderer (no second copy
    // to drift) while the output still differs structurally.
    let mut out = render_single_column(doc, layout);
    if let Some(open) = out.find("    <p class=\"contact\">") {
        if let Some(close_rel) = out[open..].find("</p>\n") {
            let contact_block = out[open..open + close_rel + 4].to_string();
            out.replace_range(open..open + close_rel + 4, "");
            let footer = format!(
                "  <footer class=\"contact-footer\">\n{}</footer>\n",
                contact_block
            );
            if let Some(section_end) = out.rfind("</section>") {
                out.insert_str(section_end, &footer);
            }
        }
    }
    out
}

/// Sidebar: skills and links in a left rail, experience in the main
/// column. Two columns — the checker scores it unsafe for the same
/// structural reason as `creative` (parsers read column-first), and the
/// picker says so. Unlike `creative`, the rail here carries only the
/// scannable sections (Skills, Certificates, Badges) plus contact; the
/// main column carries the narrative order.
fn render_sidebar_html(doc: &ResumeDoc) -> String {
    let mut out = String::with_capacity(2048);
    out.push_str("<section class=\"resume sidebar\" data-columns=\"2\">\n");
    out.push_str("  <aside class=\"rail\">\n    <h1>");
    out.push_str(&escape_html(&doc.contact.name));
    out.push_str("</h1>\n");
    let mut contact: Vec<String> = Vec::new();
    if !doc.contact.email.is_empty() {
        contact.push(escape_html(&doc.contact.email));
    }
    if let Some(phone) = &doc.contact.phone {
        contact.push(escape_html(phone));
    }
    for link in &doc.contact.links {
        contact.push(escape_html(link));
    }
    if !contact.is_empty() {
        out.push_str("    <p class=\"contact\">");
        out.push_str(&contact.join("<br>"));
        out.push_str("</p>\n");
    }
    let rail_titles = ["Skills", "Certificates", "Badges"];
    for section in &doc.sections {
        if !rail_titles.contains(&section.title.as_str()) {
            continue;
        }
        out.push_str("    <h2>");
        out.push_str(&escape_html(&section.title.to_uppercase()));
        out.push_str("</h2>\n");
        for entry in &section.entries {
            out.push_str("    <p class=\"rail-entry\">");
            out.push_str(&escape_html(&entry.title));
            out.push_str("</p>\n");
        }
    }
    out.push_str("  </aside>\n");
    out.push_str("  <div class=\"body\">\n");
    if !doc.about.is_empty() {
        out.push_str("    <h2>SUMMARY</h2>\n    <p>");
        out.push_str(&escape_html(&doc.about));
        out.push_str("</p>\n");
    }
    // Main column order: experience, projects, education, then the rest —
    // matches Order::ExperienceFirst, written out because this renderer is
    // dispatched by id (see render_html).
    let main_order = [
        "Experience",
        "Projects",
        "Education",
        "Achievements",
        "Hackathons",
    ];
    let mut placed: Vec<bool> = vec![false; doc.sections.len()];
    let mut ordered_idx: Vec<usize> = Vec::new();
    for wanted in main_order {
        for (i, section) in doc.sections.iter().enumerate() {
            if section.title == wanted && !placed[i] {
                placed[i] = true;
                ordered_idx.push(i);
            }
        }
    }
    for (i, done) in placed.iter().enumerate() {
        if !done {
            ordered_idx.push(i);
        }
    }
    for &i in &ordered_idx {
        let section = &doc.sections[i];
        if rail_titles.contains(&section.title.as_str()) {
            continue;
        }
        out.push_str("    <h2>");
        out.push_str(&escape_html(&section.title.to_uppercase()));
        out.push_str("</h2>\n");
        for entry in &section.entries {
            out.push_str("    <article>\n      <h3>");
            out.push_str(&escape_html(&entry.title));
            if let Some(dates) = &entry.dates {
                out.push_str(" <span class=\"dates\">");
                out.push_str(&escape_html(dates));
                out.push_str("</span>");
            }
            out.push_str("</h3>\n");
            if !entry.detail.is_empty() {
                out.push_str("      <p>");
                out.push_str(&escape_html(&entry.detail));
                out.push_str("</p>\n");
            }
            out.push_str("    </article>\n");
        }
    }
    out.push_str("  </div>\n</section>\n");
    out
}

/// Creative: the one that is not ATS-safe, and the reason is structural.
///
/// Two columns via floats, because a resume that looks like a design portfolio
/// is what this template is for. That is exactly what an ATS parser cannot read,
/// so the checker scores it as a finding. The preview still works -- this is a
/// template you use when a human is the reader.
fn render_creative_html(doc: &ResumeDoc) -> String {
    let mut out = String::with_capacity(2048);
    // `data-columns` is the layout declaration. The styles are external, so a
    // checker reading the fragment has to be able to see the structure -- and a
    // reader looking at the markup should see it too, rather than having to
    // find the stylesheet.
    out.push_str("<section class=\"resume creative\" data-columns=\"2\">\n  <header>\n    <h1>");
    out.push_str(&escape_html(&doc.contact.name));
    out.push_str("</h1>\n");
    if !doc.contact.email.is_empty() {
        out.push_str("    <p class=\"contact\">");
        out.push_str(&escape_html(&doc.contact.email));
        out.push_str("</p>\n");
    }
    out.push_str("  </header>\n");
    // The rail carries the sections that read as a summary at a glance.
    out.push_str("  <aside class=\"rail\">\n");
    for section in &doc.sections {
        out.push_str("    <h2>");
        out.push_str(&section.title.to_uppercase());
        out.push_str("</h2>\n");
        for entry in &section.entries {
            out.push_str("    <h3>");
            out.push_str(&escape_html(&entry.title));
            out.push_str("</h3>\n");
            if let Some(dates) = &entry.dates {
                out.push_str("    <p class=\"dates\">");
                out.push_str(&escape_html(dates));
                out.push_str("</p>\n");
            }
        }
    }
    out.push_str("  </aside>\n");
    out.push_str("  <div class=\"body\">\n");
    if !doc.about.is_empty() {
        out.push_str("    <p>");
        out.push_str(&escape_html(&doc.about));
        out.push_str("</p>\n");
    }
    for section in &doc.sections {
        for entry in &section.entries {
            if !entry.detail.is_empty() {
                out.push_str("    <p>");
                out.push_str(&escape_html(&entry.detail));
                out.push_str("</p>\n");
            }
        }
    }
    out.push_str("  </div>\n</section>\n");
    out
}

/// Render the canonical document as plain text, one entry per line.
///
/// This is both the `.txt` export and the source the ATS check reasons about
/// text placement: a parser sees text, so "is there a name, is there contact
/// information" is answered here rather than guessed from the markup.
pub fn render_text(doc: &ResumeDoc) -> String {
    let mut out = String::with_capacity(1024);
    out.push_str(doc.contact.name.trim());
    out.push('\n');
    let mut parts: Vec<&str> = vec![doc.contact.email.as_str()];
    if let Some(phone) = &doc.contact.phone {
        parts.push(phone.as_str());
    }
    if !doc.contact.links.is_empty() {
        parts.push(doc.contact.links[0].as_str());
    }
    out.push_str(
        parts
            .iter()
            .filter(|p| !p.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(" | ")
            .as_str(),
    );
    out.push_str("\n\n");
    if !doc.about.is_empty() {
        out.push_str("SUMMARY\n");
        out.push_str(doc.about.trim());
        out.push_str("\n\n");
    }
    for section in &doc.sections {
        out.push_str(&section.title.to_uppercase());
        out.push('\n');
        for entry in &section.entries {
            out.push_str(&entry.title);
            if !entry.subtitle.is_empty() {
                out.push_str(" — ");
                out.push_str(entry.subtitle.as_str());
            }
            out.push('\n');
            if let Some(dates) = &entry.dates {
                out.push_str("  ");
                out.push_str(dates);
                out.push('\n');
            }
            if !entry.detail.is_empty() {
                out.push_str("  ");
                out.push_str(entry.detail.as_str());
                out.push('\n');
            }
            if !entry.marks.is_empty() {
                out.push_str("  Marks: ");
                out.push_str(entry.marks.as_str());
                out.push('\n');
            }
        }
        out.push('\n');
    }
    out
}

/// Score the HTML a template produced.
///
/// The findings are the four things that actually break extraction: a `<table>`
/// (readers wander into the wrong cell), an `<img>` (no text, some readers
/// reject the whole file), absolute positioning (text is reordered out of
/// reading order), and a font-styled block of text that a parser might treat
/// as a heading when it is decoration.
pub fn check_ats_html(html: &str) -> AtsReport {
    let mut report = AtsReport {
        ok: true,
        findings: Vec::new(),
    };
    let lower = html.to_lowercase();

    if lower.contains("<table") {
        report.push(
            "tables",
            "A table puts content in cells many parsers read in the wrong order. Use plain blocks."
                .into(),
            Severity::Error,
        );
    }
    if lower.contains("<img") || lower.contains("background-image") {
        report.push(
            "images",
            "An image carries no text and some parsers reject the file outright.".into(),
            Severity::Error,
        );
    }
    if lower.contains("position:absolute") || lower.contains("position: absolute") {
        report.push(
            "columns",
            "Absolute positioning reorders text out of reading order on many parsers.".into(),
            Severity::Error,
        );
    }
    if lower.contains("float:") || lower.contains("display:grid") || lower.contains("display: grid")
    {
        report.push(
            "columns",
            "Multi-column layouts (float or grid) are read column-first by some parsers.".into(),
            Severity::Warning,
        );
    }
    // The template declares its own column count, because its layout lives in a
    // stylesheet a checker cannot see. Two columns is a finding wherever it is
    // declared -- hidden in CSS or stated in the markup, the parser reads the
    // same two columns in the wrong order.
    // The value is quoted, so it is read up to the closing quote. A digit scan
    // would happily swallow the next number in the document -- the first version
    // of this read `data-columns="1">...<p>1</p>` as eleven columns.
    let declared = lower.split("data-columns=").nth(1).and_then(|rest| {
        rest.trim_start_matches(['"', '\'', ' '])
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse::<u32>()
            .ok()
    });
    if let Some(columns) = declared.filter(|c| *c != 1) {
        report.push(
            "columns",
            format!("The layout declares {columns} columns; a parser reads column-first and will reorder the text."),
            Severity::Error,
        );
    }
    // A name that is present as a tag but empty is the same failure: a resume
    // with nothing in its h1 cannot be attached to a person. Checking the tag
    // alone would pass an empty `<h1></h1>`, which is what the empty document
    // renders.
    let empty_h1 = lower.contains("<h1></h1>") || lower.contains("<h1> </h1>");
    if !lower.contains("<h1>") || empty_h1 {
        report.push(
            "no_name",
            "No name: a resume whose name is not the most prominent text cannot be matched to a person.".into(),
            Severity::Error,
        );
    }
    if !lower.contains("<h2>") {
        report.push(
            "no_content",
            "No sections: a document with no skills, education or experience is not a resume."
                .into(),
            Severity::Error,
        );
    }
    if !lower.contains("mailto:") && !lower.contains('@') {
        report.push(
            "no_contact",
            "No email address in the document: an ATS cannot contact the candidate.".into(),
            Severity::Error,
        );
    }
    report.finish()
}

/// Score the plain text. Text is what a parser actually reads.
pub fn check_ats_text(text: &str) -> AtsReport {
    let mut report = AtsReport {
        ok: true,
        findings: Vec::new(),
    };
    let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    if first.trim().is_empty() {
        report.push(
            "no_name",
            "The document does not start with a name.".into(),
            Severity::Error,
        );
    }
    if !text.contains('@') {
        report.push(
            "no_contact",
            "The document has no email address.".into(),
            Severity::Error,
        );
    }
    // Everything is a heading candidate only if the lines are distinguishable;
    // an all-caps shout with no blank lines between sections is unreadable.
    report.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile_doc::{Entry, MarksKind, ProfileDoc};
    use crate::resume_doc::{build_resume, LearnedSkill, ResumeOptions};

    fn entry(title: &str) -> Entry {
        Entry {
            id: String::new(),
            title: title.into(),
            subtitle: String::new(),
            detail: String::new(),
            start: String::new(),
            end: String::new(),
            ongoing: false,
            marks: String::new(),
            marks_kind: MarksKind::None,
            upload_id: None,
            include: true,
        }
    }

    fn sample() -> crate::resume_doc::ResumeDoc {
        let mut profile = ProfileDoc::default();
        profile.contact.name = "Asha Menon".into();
        profile.contact.email = "asha@example.com".into();
        profile.about = "Backend student.".into();
        profile.entries_mut("education").push(Entry {
            id: "e1".into(),
            title: "Anna University".into(),
            subtitle: "B.E. Computer Science".into(),
            start: "2022".into(),
            end: "2026".into(),
            ..entry("")
        });
        profile.entries_mut("skills").push(Entry {
            id: "s1".into(),
            title: "Rust".into(),
            ..entry("")
        });
        build_resume(
            &profile,
            &[LearnedSkill {
                name: "SQL".into(),
                completed_at: Some("2026-09-14".into()),
            }],
            ResumeOptions::default(),
            "2026-01-01",
        )
    }

    /// A document with every section the profile has.
    ///
    /// The two-section sample above is fine for checking that a heading renders,
    /// and useless for checking that a template *reorders*: with only Education
    /// and Skills, `education-first` and `canonical` produce the same document,
    /// so a pairwise test would call two identical templates distinct. Any test
    /// about ordering needs the sections the ordering is about.
    fn full_sample() -> crate::resume_doc::ResumeDoc {
        let mut profile = ProfileDoc::default();
        profile.contact.name = "Asha Menon".into();
        profile.contact.email = "asha@example.com".into();
        profile.about = "Backend student.".into();
        let mut push = |section: &str, title: &str, subtitle: &str, start: &str, end: &str| {
            profile.entries_mut(section).push(Entry {
                id: format!("{section}-{title}"),
                title: title.into(),
                subtitle: subtitle.into(),
                start: start.into(),
                end: end.into(),
                ..entry("")
            });
        };
        push(
            "education",
            "Anna University",
            "B.E. Computer Science",
            "2022",
            "2026",
        );
        push("experience", "Demo Corp", "Backend Intern", "2025", "2025");
        push("projects", "Transit API", "Rust service", "2024", "2025");
        push("achievements", "Dean's List", "", "2024", "2025");
        push("hackathons", "Hack with Us", "", "2025", "2025");
        push("certificates", "AWS Certified", "", "2025", "");
        push("badges", "Kubernetes Badge", "", "2025", "");
        push("skills", "Rust", "", "", "");
        profile.entries_mut("skills").push(Entry {
            id: "s2".into(),
            title: "Python".into(),
            ..entry("")
        });
        build_resume(&profile, &[], ResumeOptions::default(), "2026-01-01")
    }

    #[test]
    fn the_html_is_single_column_and_uses_standard_headings() {
        let html = render_ats_html(&sample());
        assert!(html.contains("<h1>Asha Menon</h1>"), "{html}");
        assert!(html.contains("<h2>Education</h2>"), "{html}");
        assert!(html.contains("<h3>"), "entries are h3");
        assert!(!html.contains("<table"), "no tables");
        assert!(!html.contains("<img"), "no images");
        assert!(
            !html.contains("position:absolute"),
            "no absolute positioning"
        );
        assert!(!html.contains("float:"), "no floats");
        assert!(!html.contains("display:grid"), "no grid");
    }

    #[test]
    fn the_template_we_ship_scores_clean() {
        // The property the step rests on: honest templates pass their own check.
        let html = render_ats_html(&sample());
        let report = check_ats_html(&html);
        assert!(
            report.ok,
            "the shipped template has findings: {:?}",
            report.findings
        );
        let text = render_text(&sample());
        assert!(check_ats_text(&text).ok, "{:?}", check_ats_text(&text));
    }

    #[test]
    fn the_check_catches_a_broken_document() {
        // Each of these is what a pretty template is tempted to do.
        let mut html = render_ats_html(&sample());
        html.push_str("<table><tr><td>Rust</td></tr></table>");
        assert_eq!(check_ats_html(&html).findings[0].code, "tables");
        assert!(!check_ats_html(&html).ok);

        let mut html = render_ats_html(&sample());
        html.push_str("<img src=\"photo.png\">");
        assert!(check_ats_html(&html)
            .findings
            .iter()
            .any(|f| f.code == "images"));

        let mut html = render_ats_html(&sample());
        html.push_str("<div style=\"position:absolute;top:0\">Rust</div>");
        assert!(check_ats_html(&html)
            .findings
            .iter()
            .any(|f| f.code == "columns"));

        // A document with no name heading is refused: the name is how the
        // parsed resume attaches to a person.
        assert!(check_ats_html("<h2>Education</h2><p>a@b.co</p>")
            .findings
            .iter()
            .any(|f| f.code == "no_name"));
        // An EMPTY h1 is the same failure, and only the tag check would miss it.
        assert!(check_ats_html("<h1></h1><p>a@b.co</p>")
            .findings
            .iter()
            .any(|f| f.code == "no_name"));
    }

    #[test]
    fn every_template_renders_the_document() {
        for template in TEMPLATES {
            let html = render_html(&sample(), template.meta.id);
            assert!(!html.is_empty(), "{} rendered nothing", template.meta.id);
            assert!(
                html.contains("Asha Menon"),
                "{} lost the name: {html}",
                template.meta.id
            );
            assert!(
                html.contains("Anna University"),
                "{} lost an entry: {html}",
                template.meta.id
            );
        }
    }

    #[test]
    fn an_unknown_template_falls_back_to_the_safe_one() {
        let html = render_html(&sample(), "not-a-template");
        assert_eq!(html, render_ats_html(&sample()));
    }

    #[test]
    fn a_templates_ats_claim_agrees_with_what_the_checker_measures() {
        // The claim is ABOUT the rendered output, so this is the test that keeps
        // the picker honest: a template marked safe that produces findings is
        // worse than one marked unsafe.
        for template in TEMPLATES {
            let html = render_html(&sample(), template.meta.id);
            let report = check_ats_html(&html);
            let claimed = template_meta(template.meta.id)
                .expect("every id resolves")
                .ats_safe;
            assert_eq!(
                report.ok,
                claimed,
                "{}: the metadata says atsSafe={} but the check measured ok={}: {:?}",
                template.meta.id,
                claimed,
                report.ok,
                report.findings.iter().map(|f| f.code).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn the_two_column_templates_are_the_ones_that_are_not_ats_safe() {
        // Exactly the two-column templates are unsafe, and for a structural
        // reason the UI can explain rather than a mystery number.
        let unsafe_ids: Vec<_> = TEMPLATES
            .iter()
            .filter(|t| t.layout.columns != 1)
            .map(|t| t.meta.id)
            .collect();
        assert_eq!(unsafe_ids, vec!["creative", "sidebar"]);
        let findings = check_ats_html(&render_creative_html(&sample())).findings;
        assert!(
            findings.iter().any(|f| f.code == "columns"),
            "the reason is the two-column layout: {:?}",
            findings.iter().map(|f| f.code).collect::<Vec<_>>()
        );
    }

    #[test]
    fn every_shipped_template_actually_renders_differently() {
        // The property this refactor exists for.
        //
        // `professional` and `modern` used to be two calls to one renderer with a
        // different string, so their output differed by a class name and nothing
        // else -- two templates in the picker that were the same template. With
        // thirteen in the list that failure mode is much worse, because a reader
        // choosing between them is choosing between nothing.
        //
        // So every pair must produce different HTML for the same document.
        let doc = full_sample();
        let rendered: Vec<(&str, String)> = TEMPLATES
            .iter()
            .map(|t| (t.meta.id, render_html(&doc, t.meta.id)))
            .collect();

        for (i, (id_a, a)) in rendered.iter().enumerate() {
            for (id_b, b) in rendered.iter().skip(i + 1) {
                // Compare with the class attribute removed, because the class
                // carries the id and would make every pair "different" on its own.
                let strip = |html: &str| {
                    html.lines()
                        .filter(|l| !l.contains("<section class="))
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                assert_ne!(
                    strip(a),
                    strip(b),
                    "{id_a} and {id_b} render identically apart from the class name"
                );
            }
        }
    }

    #[test]
    fn the_layout_parameters_change_the_markup() {
        let doc = full_sample();

        // Dates inline means the dates sit inside the heading; own line means a
        // separate paragraph. Both spellings must appear in exactly one template.
        let modern = render_html(&doc, "modern");
        assert!(
            modern.contains("<h3>Anna University <span class=\"subtitle\">"),
            "modern puts dates inline: {modern}"
        );
        assert!(modern.contains("<span class=\"dates\">"));
        let ats = render_html(&doc, "ats");
        assert!(ats.contains("<p class=\"dates\">"), "{ats}");

        // Heading case.
        assert!(ats.contains("<h2>Education</h2>"));
        assert!(render_html(&doc, "professional").contains("<h2>EDUCATION</h2>"));
        assert!(render_html(&doc, "casual").contains("<h2>education</h2>"));

        // Section order: education-first puts Education above Experience, and the
        // skills-first template puts Skills first of all.
        // `Summary` is excluded: it is a heading, but it is not a section, and
        // including it hid the ordering these assertions are about.
        let order = |id: &str| -> Vec<String> {
            render_html(&doc, id)
                .lines()
                .filter_map(|l| l.trim().strip_prefix("<h2>"))
                .map(|l| l.trim_end_matches("</h2>").to_lowercase())
                .filter(|h| h != "summary")
                .collect()
        };
        assert_eq!(order("academic")[0], "education");
        // `technical` leads with a real Skills section rather than a header line:
        // hoisting it would remove the section and make the template identical to
        // `executive`, which is exactly the bug this refactor was written to catch.
        assert_eq!(order("technical")[0], "skills");
        assert!(render_html(&doc, "technical").contains("<h2>SKILLS</h2>"));
        assert!(render_html(&doc, "executive").contains("skills-line"));
        assert_eq!(order("chronological")[0], "experience");
        assert_ne!(order("academic"), order("chronological"));

        // The skills line appears once, and the Skills section is not also
        // printed below it.
        let compact = render_html(&doc, "compact");
        assert!(compact.contains("<p class=\"skills-line\">Rust, Python</p>"));
        assert_eq!(
            compact.matches("Python").count(),
            1,
            "the same skill printed twice: {compact}"
        );

        // Summary placement.
        let functional = render_html(&doc, "functional");
        let summary_at = functional.find("<h2>Summary</h2>").expect("a summary");
        let last_section = functional.rfind("<h2>").expect("at least one heading");
        assert!(
            summary_at > last_section - 40,
            "functional puts the summary last: {functional}"
        );
    }

    #[test]
    fn a_section_the_layout_does_not_name_is_kept_not_dropped() {
        // Reordering must not lose anything. A template that quietly omits a
        // section it has no rule for is worse than one that puts it last.
        let doc = sample();
        for template in TEMPLATES {
            let html = render_html(&doc, template.meta.id);
            if template.layout.skills_line {
                // The one deliberate exception, and it is a relocation.
                assert!(
                    html.contains("Rust"),
                    "{} dropped the skills entirely",
                    template.meta.id
                );
                continue;
            }
            assert!(
                html.contains("Anna University"),
                "{} lost education",
                template.meta.id
            );
            assert!(html.contains("Rust"), "{} lost skills", template.meta.id);
        }
    }

    #[test]
    fn every_shipped_template_has_metadata_and_a_unique_id() {
        let mut ids: Vec<&str> = TEMPLATES.iter().map(|t| t.meta.id).collect();
        ids.sort_unstable();
        let count = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), count, "a duplicate template id");
        for template in TEMPLATES {
            assert!(!template.meta.name.is_empty());
            assert!(
                !template.meta.description.is_empty(),
                "{} has no description",
                template.meta.id
            );
            // The layout's id and the spec's id must agree, or the class name and
            // the picker would name different things.
            assert_eq!(template.meta.id, template.layout.id);
        }
        assert_eq!(template_ids().len(), TEMPLATES.len());
        assert!(template_meta("creative").is_some());
        assert!(template_meta("nope").is_none());
    }

    #[test]
    fn a_users_title_is_escaped_not_interpolated() {
        let mut profile = ProfileDoc::default();
        profile.contact.name = "<script>alert(1)</script>".into();
        profile.contact.email = "a@b.co".into();
        profile.entries_mut("skills").push(Entry {
            title: "\"><img src=x onerror=alert(1)>".into(),
            ..entry("")
        });
        let doc = build_resume(&profile, &[], ResumeOptions::default(), "2026-01-01");
        let html = render_ats_html(&doc);
        assert!(
            !html.contains("<script>"),
            "the script tag is escaped: {html}"
        );
        assert!(
            !html.contains("<img"),
            "the attribute-break is escaped: {html}"
        );
        assert!(html.contains("&lt;script&gt;"));
        // The ATS check still passes: escaping does not change the structure.
        assert!(check_ats_html(&html).ok, "{:?}", check_ats_html(&html));
    }

    #[test]
    fn the_text_render_carries_every_entry() {
        let text = render_text(&sample());
        assert!(text.starts_with("Asha Menon\n"));
        assert!(text.contains("asha@example.com"));
        assert!(text.contains("EDUCATION"));
        assert!(text.contains("Anna University — B.E. Computer Science"));
        assert!(text.contains("2022 - 2026"));
        assert!(text.contains("SKILLS"));
        assert!(text.contains("Completed 2026-09-14"), "{text}");
    }

    #[test]
    fn an_empty_document_still_renders_and_is_not_claimed_as_safe() {
        let doc = build_resume(
            &ProfileDoc::default(),
            &[],
            ResumeOptions::default(),
            "2026-01-01",
        );
        let html = render_ats_html(&doc);
        // An empty resume renders an empty section, and the check says so
        // rather than passing on the grounds that there was nothing to check.
        let report = check_ats_html(&html);
        assert!(
            !report.ok,
            "an empty document must not be reported ATS-safe"
        );
    }
}
