use pulldown_cmark::{Event, Parser, Tag, TagEnd};

pub enum Block {
    Heading(String),
    Paragraph(String),
    Item { depth: usize, marker: String, text: String },
    Quote(String),
    Rule,
}

pub fn blocks(markdown: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut text = String::new();
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut markers: Vec<String> = Vec::new();
    let mut quote_depth = 0;

    let flush = |text: &mut String, blocks: &mut Vec<Block>, markers: &mut Vec<String>, lists: &[Option<u64>], quote_depth: usize| {
        let line = text.trim().to_string();

        text.clear();

        if line.is_empty() {
            return;
        }

        let block = match markers.pop() {
            Some(marker) => Block::Item {
                depth: lists.len().saturating_sub(1),
                marker,
                text: line,
            },

            None if quote_depth > 0 => Block::Quote(line),
            None => Block::Paragraph(line),
        };

        blocks.push(block);
    };

    for event in Parser::new(markdown) {
        match event {
            Event::Start(Tag::List(start)) => {
                flush(&mut text, &mut blocks, &mut markers, &lists, quote_depth);
                lists.push(start);
            }

            Event::End(TagEnd::List(_)) => {
                flush(&mut text, &mut blocks, &mut markers, &lists, quote_depth);
                lists.pop();
            }

            Event::Start(Tag::Item) => {
                flush(&mut text, &mut blocks, &mut markers, &lists, quote_depth);

                let marker = match lists.last_mut() {
                    Some(Some(number)) => {
                        let label = format!("{number}.");

                        *number += 1;

                        label
                    }

                    _ => "\u{2022}".to_string(),
                };

                markers.push(marker);
            }

            Event::Start(Tag::BlockQuote(_)) => {
                flush(&mut text, &mut blocks, &mut markers, &lists, quote_depth);
                quote_depth += 1;
            }

            Event::End(TagEnd::BlockQuote(_)) => {
                flush(&mut text, &mut blocks, &mut markers, &lists, quote_depth);
                quote_depth = quote_depth.saturating_sub(1);
            }

            Event::End(TagEnd::Heading(_)) => {
                let heading = text.trim().to_string();

                text.clear();

                if !heading.is_empty() {
                    blocks.push(Block::Heading(heading));
                }
            }

            Event::End(TagEnd::Paragraph | TagEnd::Item | TagEnd::CodeBlock) => {
                flush(&mut text, &mut blocks, &mut markers, &lists, quote_depth);
            }

            Event::Text(part) | Event::Code(part) => text.push_str(&part),
            Event::SoftBreak => text.push(' '),
            Event::HardBreak => text.push('\n'),

            Event::Rule => {
                flush(&mut text, &mut blocks, &mut markers, &lists, quote_depth);
                blocks.push(Block::Rule);
            }

            _ => {}
        }
    }

    flush(&mut text, &mut blocks, &mut markers, &lists, quote_depth);

    blocks
}
