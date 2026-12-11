use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default)]
pub struct FrontmatterParsed {
    pub name: Option<String>,
    pub description: Option<String>,
    pub fields: Vec<(String, String)>,
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarkdownBlock {
    pub kind: String,
    pub level: u8,
    pub language: String,
    pub plain_text: String,
    pub html: String,
}

struct ThemePalette {
    text_color: &'static str,
    muted_color: &'static str,
    heading_color: &'static str,
    accent_color: &'static str,
    code_bg: &'static str,
    code_fg: &'static str,
    border_color: &'static str,
    table_head_bg: &'static str,
    pill_bg: &'static str,
}

fn palette_for(theme: &str) -> ThemePalette {
    if theme.eq_ignore_ascii_case("dark") {
        ThemePalette {
            text_color: "#E6EDF7",
            muted_color: "#98A7BC",
            heading_color: "#F8FAFC",
            accent_color: "#7B9CFF",
            code_bg: "#151C28",
            code_fg: "#B9D2FF",
            border_color: "#2E3A4E",
            table_head_bg: "#202A3B",
            pill_bg: "#1B2434",
        }
    } else {
        ThemePalette {
            text_color: "#1E293B",
            muted_color: "#5B6B7F",
            heading_color: "#0F172A",
            accent_color: "#4F6EF7",
            code_bg: "#EEF2FA",
            code_fg: "#2E459C",
            border_color: "#D3DCEB",
            table_head_bg: "#E7EDF8",
            pill_bg: "#EFF4FC",
        }
    }
}

pub fn split_frontmatter(raw: &str) -> FrontmatterParsed {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed_bom = normalized.trim_start_matches('\u{feff}');
    let lines: Vec<&str> = trimmed_bom.split('\n').collect();

    let mut first_idx = 0usize;
    while first_idx < lines.len() && lines[first_idx].trim().is_empty() {
        first_idx += 1;
    }
    if first_idx >= lines.len() || lines[first_idx].trim() != "---" {
        return FrontmatterParsed {
            body: trimmed_bom.to_string(),
            ..Default::default()
        };
    }

    let mut close_idx = None;
    for (idx, line) in lines.iter().enumerate().skip(first_idx + 1) {
        if line.trim() == "---" {
            close_idx = Some(idx);
            break;
        }
    }

    let Some(end_line_idx) = close_idx else {
        return FrontmatterParsed {
            body: trimmed_bom.to_string(),
            ..Default::default()
        };
    };

    let yaml_lines = &lines[first_idx + 1..end_line_idx];
    let body = if end_line_idx + 1 < lines.len() {
        lines[end_line_idx + 1..].join("\n")
    } else {
        String::new()
    };

    let mut parsed = FrontmatterParsed {
        body,
        ..Default::default()
    };

    let mut current_key: Option<String> = None;
    let mut current_val = String::new();

    for line in yaml_lines {
        let trim = line.trim();
        if trim.is_empty() || trim.starts_with('#') {
            continue;
        }
        if !line.starts_with(' ') && !line.starts_with('\t') {
            if let Some((k, v)) = line.split_once(':') {
                if let Some(prev_k) = current_key.take() {
                    push_frontmatter_field(&mut parsed, prev_k, current_val.trim().to_string());
                    current_val.clear();
                }
                let key = k.trim().to_string();
                let val = strip_quotes(v.trim());
                if val == "|" || val == ">" || val == "|-" || val == ">-" || val.is_empty() {
                    current_key = Some(key);
                } else {
                    push_frontmatter_field(&mut parsed, key, val);
                }
                continue;
            }
        }
        if current_key.is_some() {
            if !current_val.is_empty() {
                current_val.push(' ');
            }
            current_val.push_str(trim);
        }
    }
    if let Some(prev_k) = current_key.take() {
        push_frontmatter_field(&mut parsed, prev_k, current_val.trim().to_string());
    }

    parsed
}

fn push_frontmatter_field(parsed: &mut FrontmatterParsed, key: String, val: String) {
    if val.is_empty() {
        return;
    }
    match key.to_ascii_lowercase().as_str() {
        "name" => parsed.name = Some(val.clone()),
        "description" => parsed.description = Some(val.clone()),
        _ => {}
    }
    parsed.fields.push((key, val));
}

fn strip_quotes(s: &str) -> String {
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"'))
            || (s.starts_with('\'') && s.ends_with('\'')))
    {
        s[1..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}

pub fn parse_markdown_blocks(raw_markdown: &str, theme: &str) -> Vec<MarkdownBlock> {
    let fm = split_frontmatter(raw_markdown);
    let pal = palette_for(theme);
    let mut blocks = Vec::new();

    if !fm.fields.is_empty() {
        let mut fm_html = String::new();
        let mut fm_plain = String::new();
        for (k, v) in &fm.fields {
            if !fm_plain.is_empty() {
                fm_plain.push('\n');
            }
            fm_plain.push_str(&format!("{k}: {v}"));
            fm_html.push_str(&format!(
                "<div style=\"margin:2px 0; font-size:12px; color:{};\"><strong style=\"color:{};\">{}</strong>: {}</div>",
                pal.muted_color,
                pal.accent_color,
                escape_html(k),
                escape_html(v)
            ));
        }
        blocks.push(MarkdownBlock {
            kind: "frontmatter".to_string(),
            level: 0,
            language: String::new(),
            plain_text: fm_plain,
            html: fm_html,
        });
    }

    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);

    let events: Vec<Event> = Parser::new_ext(&fm.body, options).collect();
    let mut idx = 0usize;

    while idx < events.len() {
        match &events[idx] {
            Event::Start(Tag::CodeBlock(kind)) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(l) => l.trim().to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                idx += 1;
                let mut code_buf = String::new();
                while idx < events.len() {
                    match &events[idx] {
                        Event::End(TagEnd::CodeBlock) => {
                            idx += 1;
                            break;
                        }
                        Event::Text(t) => code_buf.push_str(t),
                        Event::SoftBreak | Event::HardBreak => code_buf.push('\n'),
                        _ => {}
                    }
                    idx += 1;
                }
                emit_chunked_code_blocks(&mut blocks, &lang, &code_buf, &pal);
            }
            Event::Start(tag) => {
                let kind_name = match tag {
                    Tag::Heading { .. } => "heading",
                    Tag::Paragraph => "paragraph",
                    Tag::BlockQuote(_) => "blockquote",
                    Tag::List(_) => "list",
                    Tag::Table(_) => "table",
                    _ => "paragraph",
                }
                .to_string();
                let level = match tag {
                    Tag::Heading { level, .. } => match level {
                        HeadingLevel::H1 => 1,
                        HeadingLevel::H2 => 2,
                        HeadingLevel::H3 => 3,
                        _ => 4,
                    },
                    _ => 0,
                };

                let start_idx = idx;
                let mut depth = 1usize;
                idx += 1;
                while idx < events.len() && depth > 0 {
                    match &events[idx] {
                        Event::Start(_) => depth += 1,
                        Event::End(_) => depth -= 1,
                        _ => {}
                    }
                    idx += 1;
                }
                let slice = &events[start_idx..idx];
                let (frag_html, frag_plain) = render_events_fragment(slice, &pal);
                if !frag_html.trim().is_empty() {
                    blocks.push(MarkdownBlock {
                        kind: kind_name,
                        level,
                        language: String::new(),
                        plain_text: frag_plain.trim().to_string(),
                        html: frag_html,
                    });
                }
            }
            Event::Rule => {
                blocks.push(MarkdownBlock {
                    kind: "rule".to_string(),
                    level: 0,
                    language: String::new(),
                    plain_text: "---".to_string(),
                    html: String::new(),
                });
                idx += 1;
            }
            _ => {
                idx += 1;
            }
        }
    }

    if blocks.is_empty() {
        blocks.push(MarkdownBlock {
            kind: "paragraph".to_string(),
            level: 0,
            language: String::new(),
            plain_text: "(文档内容为空)".to_string(),
            html: format!("<p style=\"color:{};\">(文档内容为空)</p>", pal.muted_color),
        });
    }

    blocks
}

fn emit_chunked_code_blocks(
    out: &mut Vec<MarkdownBlock>,
    lang: &str,
    code_buf: &str,
    pal: &ThemePalette,
) {
    let trimmed = code_buf.trim_end_matches('\n');
    let lines: Vec<&str> = if trimmed.is_empty() {
        vec![""]
    } else {
        trimmed.lines().collect()
    };

    const MAX_LINES_PER_BLOCK: usize = 45;
    for (chunk_idx, chunk) in lines.chunks(MAX_LINES_PER_BLOCK).enumerate() {
        let text = chunk.join("\n");
        let label = if chunk_idx == 0 {
            lang.to_string()
        } else if lang.is_empty() {
            "(续)".to_string()
        } else {
            format!("{lang} (续)")
        };
        let html = format!(
            "<pre style=\"margin:0; font-family:'Cascadia Mono','Consolas',monospace; font-size:12px; color:{}; white-space:pre-wrap;\">{}</pre>",
            pal.code_fg,
            escape_html(&text)
        );
        out.push(MarkdownBlock {
            kind: "code".to_string(),
            level: 0,
            language: label,
            plain_text: text,
            html,
        });
    }
}

fn render_events_fragment(events: &[Event], pal: &ThemePalette) -> (String, String) {
    let mut html_body = String::new();
    let mut plain_body = String::new();
    let mut in_table_head = false;
    let mut tbody_opened = false;
    let mut in_blockquote = false;

    for event in events {
        match event {
            Event::Start(tag) => match tag {
                Tag::Heading { level, .. } => {
                    let (tag_name, size_px) = match level {
                        HeadingLevel::H1 => ("h1", 19),
                        HeadingLevel::H2 => ("h2", 16),
                        HeadingLevel::H3 => ("h3", 14),
                        _ => ("h4", 13),
                    };
                    html_body.push_str(&format!(
                        "<{tag_name} style=\"color:{}; font-size:{size_px}px; font-weight:600; margin:6px 0 4px 0;\">",
                        pal.heading_color
                    ));
                }
                Tag::Paragraph => {
                    if in_blockquote {
                        html_body.push_str(&format!(
                            "<p style=\"margin:2px 0; color:{}; line-height:1.55;\">",
                            pal.muted_color
                        ));
                    } else {
                        html_body.push_str(&format!(
                            "<p style=\"margin:3px 0; color:{}; line-height:1.6;\">",
                            pal.text_color
                        ));
                    }
                }
                Tag::BlockQuote(_) => {
                    in_blockquote = true;
                    html_body.push_str(&format!(
                        "<div style=\"margin:2px 0; color:{};\">",
                        pal.muted_color
                    ));
                }
                Tag::CodeBlock(_) => {
                    html_body.push_str(&format!(
                        "<pre style=\"margin:6px 0; padding:8px 10px; background-color:{}; color:{}; border:1px solid {}; font-family:'Cascadia Mono','Consolas',monospace; font-size:12px; white-space:pre-wrap;\">",
                        pal.code_bg, pal.code_fg, pal.border_color
                    ));
                }
                Tag::List(Some(start)) => {
                    html_body.push_str(&format!(
                        "<ol start=\"{start}\" style=\"margin:4px 0 4px 18px; color:{};\">",
                        pal.text_color
                    ));
                }
                Tag::List(None) => {
                    html_body.push_str(&format!(
                        "<ul style=\"margin:4px 0 4px 18px; color:{};\">",
                        pal.text_color
                    ));
                }
                Tag::Item => html_body.push_str("<li style=\"margin:3px 0;\">"),
                Tag::Emphasis => html_body.push_str("<em>"),
                Tag::Strong => html_body.push_str("<strong>"),
                Tag::Strikethrough => html_body.push_str("<s>"),
                Tag::Link { dest_url, .. } => {
                    let esc = escape_html(dest_url);
                    html_body.push_str(&format!(
                        "<a href=\"{esc}\" style=\"color:{}; text-decoration:none;\">",
                        pal.accent_color
                    ));
                }
                Tag::Image { .. } => {
                    html_body.push_str(&format!(
                        "<span style=\"color:{}; background-color:{}; font-size:11px;\">[图片: ",
                        pal.muted_color, pal.pill_bg
                    ));
                }
                Tag::Table(_) => {
                    tbody_opened = false;
                    html_body.push_str(&format!(
                        "<table width=\"100%\" cellspacing=\"0\" cellpadding=\"6\" style=\"margin:4px 0; border-collapse:collapse; border:1px solid {}; color:{};\">",
                        pal.border_color, pal.text_color
                    ));
                }
                Tag::TableHead => {
                    in_table_head = true;
                    html_body.push_str(&format!(
                        "<thead><tr style=\"background-color:{};\">",
                        pal.table_head_bg
                    ));
                }
                Tag::TableRow => {
                    if !in_table_head && !tbody_opened {
                        html_body.push_str("<tbody>");
                        tbody_opened = true;
                    }
                    html_body.push_str("<tr>");
                }
                Tag::TableCell => {
                    if in_table_head {
                        html_body.push_str(&format!(
                            "<th align=\"left\" style=\"border:1px solid {}; padding:6px 8px; font-weight:600; color:{};\">",
                            pal.border_color, pal.heading_color
                        ));
                    } else {
                        html_body.push_str(&format!(
                            "<td style=\"border:1px solid {}; padding:6px 8px;\">",
                            pal.border_color
                        ));
                    }
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Heading(level) => {
                    let tag_name = match level {
                        HeadingLevel::H1 => "h1",
                        HeadingLevel::H2 => "h2",
                        HeadingLevel::H3 => "h3",
                        _ => "h4",
                    };
                    html_body.push_str(&format!("</{tag_name}>"));
                    plain_body.push('\n');
                }
                TagEnd::Paragraph => {
                    html_body.push_str("</p>");
                    plain_body.push('\n');
                }
                TagEnd::BlockQuote(_) => {
                    in_blockquote = false;
                    html_body.push_str("</div>");
                }
                TagEnd::CodeBlock => html_body.push_str("</pre>"),
                TagEnd::List(ordered) => {
                    html_body.push_str(if *ordered { "</ol>" } else { "</ul>" });
                }
                TagEnd::Item => {
                    html_body.push_str("</li>");
                    plain_body.push('\n');
                }
                TagEnd::Emphasis => html_body.push_str("</em>"),
                TagEnd::Strong => html_body.push_str("</strong>"),
                TagEnd::Strikethrough => html_body.push_str("</s>"),
                TagEnd::Link => html_body.push_str("</a>"),
                TagEnd::Image => html_body.push_str("]</span>"),
                TagEnd::Table => {
                    if tbody_opened {
                        html_body.push_str("</tbody>");
                        tbody_opened = false;
                    }
                    html_body.push_str("</table>");
                }
                TagEnd::TableHead => {
                    in_table_head = false;
                    html_body.push_str("</tr></thead>");
                }
                TagEnd::TableRow => {
                    html_body.push_str("</tr>");
                    plain_body.push('\n');
                }
                TagEnd::TableCell => {
                    html_body.push_str(if in_table_head { "</th>" } else { "</td>" });
                    plain_body.push(' ');
                }
                _ => {}
            },
            Event::Text(text) => {
                html_body.push_str(&escape_html(text));
                plain_body.push_str(text);
            }
            Event::Code(code) => {
                html_body.push_str(&format!(
                    "<code style=\"font-family:'Cascadia Mono','Consolas',monospace; background-color:{}; color:{}; font-size:12px;\">&nbsp;{}&nbsp;</code>",
                    pal.code_bg,
                    pal.code_fg,
                    escape_html(code)
                ));
                plain_body.push_str(code);
            }
            Event::SoftBreak => {
                html_body.push(' ');
                plain_body.push(' ');
            }
            Event::HardBreak => {
                html_body.push_str("<br/>");
                plain_body.push('\n');
            }
            Event::Rule => {
                html_body.push_str(&format!(
                    "<hr style=\"border:none; border-top:1px solid {}; margin:10px 0;\"/>",
                    pal.border_color
                ));
            }
            Event::TaskListMarker(checked) => {
                let m = if *checked { "☑ " } else { "☐ " };
                html_body.push_str(m);
                plain_body.push_str(m);
            }
            Event::Html(raw_html) | Event::InlineHtml(raw_html) => {
                html_body.push_str(&escape_html(raw_html));
                plain_body.push_str(raw_html);
            }
            _ => {}
        }
    }

    (html_body, plain_body)
}

pub fn render_markdown_html(raw_markdown: &str, theme: &str) -> String {
    let fm = split_frontmatter(raw_markdown);
    let pal = palette_for(theme);

    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);

    let events: Vec<Event> = Parser::new_ext(&fm.body, options).collect();
    let (mut html_body, _) = render_events_fragment(&events, &pal);

    let mut meta_header = String::new();
    if !fm.fields.is_empty() {
        meta_header.push_str(&format!(
            "<div style=\"margin-bottom:12px; padding:8px 12px; background-color:{}; border:1px solid {};\">",
            pal.pill_bg, pal.border_color
        ));
        for (k, v) in &fm.fields {
            meta_header.push_str(&format!(
                "<div style=\"margin:2px 0; font-size:12px; color:{};\"><strong style=\"color:{};\">{}</strong>: {}</div>",
                pal.muted_color,
                pal.accent_color,
                escape_html(k),
                escape_html(v)
            ));
        }
        meta_header.push_str("</div>");
    }

    if html_body.trim().is_empty() && meta_header.is_empty() {
        html_body = format!("<p style=\"color:{};\">(文档内容为空)</p>", pal.muted_color);
    }

    format!(
        "<html><body style=\"color:{}; font-family:'Microsoft YaHei UI','Segoe UI',sans-serif; font-size:13px;\">{meta_header}{html_body}</body></html>",
        pal.text_color
    )
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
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
