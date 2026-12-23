//! Finds text that does not show whole: cut by its box, ended with an
//! ellipsis, or hanging out of the box that holds it.

use freya::engine::prelude::SkParagraph;
use freya::prelude::*;
use freya_testing::{TestingNode, TestingRunner};

/// Slack for rounding, px.
const SLACK: f32 = 1.5;

/// One line per label of `test` that does not show whole.
pub fn cut_texts(test: &TestingRunner) -> Vec<String> {
    let mut cut = Vec::new();
    let roots = test.find_many(|node, _| Some(node));
    if let Some(root) = roots.first() {
        let area = root.layout().area;
        visit(root, area, &mut cut);
    }
    cut
}

fn visit(node: &TestingNode, holder: Area, cut: &mut Vec<String>) {
    let layout = node.layout();
    let area = layout.area;
    if let Some(label) = Label::try_downcast(node.element().as_ref()) {
        let paragraph = layout
            .data
            .as_ref()
            .and_then(|data| data.downcast_ref::<SkParagraph>());
        let text = &label.text;
        if let Some(paragraph) = paragraph {
            if paragraph.did_exceed_max_lines() {
                cut.push(format!("too long for its lines: {text:?} {area:?}"));
            } else if paragraph.longest_line() > area.width() + SLACK {
                cut.push(format!("wider than its box: {text:?} {area:?}"));
            }
        }
        if area.max_x() > holder.max_x() + SLACK || area.min_x() < holder.min_x() - SLACK {
            cut.push(format!("past its holder: {text:?} {area:?} in {holder:?}"));
        } else if area.height() > holder.height() + SLACK {
            cut.push(format!(
                "taller than its holder: {text:?} {area:?} in {holder:?}"
            ));
        }
        return;
    }
    let children = node.children();
    // What scrolls sideways may be wider than its viewport.
    let sideways = area.height() < 100.
        && children
            .iter()
            .any(|child| child.layout().area.width() > area.width() + SLACK);
    for child in &children {
        let inner = child.layout().area;
        let holder = if sideways {
            inner
        } else {
            // Bounds only narrow: a box past its holder drags its text out.
            let min_x = area.min_x().max(holder.min_x());
            let max_x = area.max_x().min(holder.max_x());
            Area::new(
                (min_x, area.min_y()).into(),
                ((max_x - min_x).max(0.), area.height()).into(),
            )
        };
        visit(child, holder, cut);
    }
}
