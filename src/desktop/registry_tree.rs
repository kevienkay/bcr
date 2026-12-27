use super::*;
use std::collections::BTreeMap;

#[derive(Default)]
struct Node {
    name: String,
    depth: usize,
    lines: [Option<u32>; 2],
    present: [bool; 2],
    changed: bool,
    expanded: bool,
    branch: bool,
}

#[derive(Default)]
pub(super) struct Tree {
    nodes: Vec<Node>,
    visible: Vec<usize>,
    selected: Option<usize>,
}

impl Tree {
    pub(super) fn build(text: &[String; 2]) -> Self {
        // Store each component once, even when many keys share a long prefix.
        #[derive(Default)]
        struct Branch {
            node: Node,
            entries: [Vec<u32>; 2],
            children: BTreeMap<String, Branch>,
        }
        impl Branch {
            fn flatten(mut self, lines: &[Vec<&str>; 2], nodes: &mut Vec<Node>) -> bool {
                let section = |side: usize| {
                    self.entries[side].iter().map(move |&start| {
                        let start = start as usize + 1;
                        let length = lines[side][start..]
                            .iter()
                            .take_while(|s| !s.trim().starts_with('['))
                            .count();
                        &lines[side][start..start + length]
                    })
                };
                self.node.changed = self.entries[0].len() != self.entries[1].len()
                    || !section(0).zip(section(1)).all(|(a, b)| {
                        a.iter()
                            .filter(|s| !s.trim().is_empty())
                            .eq(b.iter().filter(|s| !s.trim().is_empty()))
                    });
                self.node.branch = !self.children.is_empty();
                let index = nodes.len();
                nodes.push(self.node);
                for child in self.children.into_values() {
                    let changed = child.flatten(lines, nodes);
                    nodes[index].changed |= changed;
                }
                nodes[index].changed
            }
        }
        let mut roots = BTreeMap::<String, Branch>::new();
        let lines = text.each_ref().map(|s| s.lines().collect::<Vec<_>>());
        for (side, source) in lines.iter().enumerate() {
            for (line, raw) in source.iter().enumerate() {
                let Some(path) = raw
                    .trim()
                    .strip_prefix('[')
                    .and_then(|s| s.strip_suffix(']'))
                else {
                    continue;
                };
                let depth = path.matches(['\\', '/']).count();
                if depth > 256 || path.len() > 32768 {
                    continue;
                }
                let mut children = &mut roots;
                for (level, name) in path.split(['\\', '/']).enumerate() {
                    let branch = children
                        .entry(name.to_lowercase())
                        .or_insert_with(|| Branch {
                            node: Node {
                                name: if name.is_empty() {
                                    tr("根键").into()
                                } else {
                                    name.to_owned()
                                },
                                depth: level,
                                expanded: true,
                                ..Default::default()
                            },
                            ..Default::default()
                        });
                    branch.node.present[side] = true;
                    if level == depth {
                        branch.node.lines[side].get_or_insert(line as u32);
                        branch.entries[side].push(line as u32);
                    }
                    children = &mut branch.children;
                }
            }
        }
        let mut nodes = Vec::new();
        for root in roots.into_values() {
            root.flatten(&lines, &mut nodes);
        }
        Self {
            visible: (0..nodes.len()).collect(),
            nodes,
            selected: None,
        }
    }

    fn toggle(&mut self, index: usize) {
        self.nodes[index].expanded = !self.nodes[index].expanded;
        self.visible.clear();
        let mut hidden_below = usize::MAX;
        for (i, node) in self.nodes.iter().enumerate() {
            if node.depth <= hidden_below {
                self.visible.push(i);
                hidden_below = if node.expanded {
                    usize::MAX
                } else {
                    node.depth
                };
            }
        }
    }

    #[cfg(windows)]
    pub(super) fn selected_key<'a>(&self, side: usize, text: &'a str) -> Option<&'a str> {
        let Some(index) = self.selected else {
            return Some("");
        };
        let line = self.nodes[index].lines[side]?;
        text.lines()
            .nth(line as usize)?
            .strip_prefix('[')?
            .strip_suffix(']')
    }
}

impl Page {
    pub(super) fn with_registry_tree(&self, editors: Div, cx: &Context<Self>) -> Div {
        if self.registry_tree.nodes.is_empty() {
            return editors;
        }
        let list = uniform_list(
            "registry-keys",
            self.registry_tree.visible.len(),
            cx.processor(|page, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|row| {
                        let i = page.registry_tree.visible[row];
                        let node = &page.registry_tree.nodes[i];
                        let (badge, color) = match node.present {
                            [true, false] => ("左", 0xd86354),
                            [false, true] => ("右", 0x299868),
                            _ if node.changed => ("≠", 0xd79934),
                            _ => ("=", 0x888888),
                        };
                        div()
                            .flex()
                            .items_center()
                            .h(px(25.))
                            .w_full()
                            .when(page.registry_tree.selected == Some(i), |d| {
                                d.bg(cx.theme().accent)
                            })
                            .child(div().w(px(24.)).pl_1().text_color(rgb(color)).child(badge))
                            .child(div().w(px(14. * node.depth.min(8) as f32)))
                            .child(
                                div()
                                    .id(("registry-fold", i))
                                    .test_support()
                                    .w(px(18.))
                                    .when(node.branch, |d| {
                                        d.cursor_pointer()
                                            .child(if node.expanded { "▾" } else { "▸" })
                                            .on_click(cx.listener(move |page, _, _, cx| {
                                                page.registry_tree.toggle(i);
                                                cx.notify()
                                            }))
                                    }),
                            )
                            .child(
                                div()
                                    .id(("registry-key", i))
                                    .test_support()
                                    .flex_1()
                                    .truncate()
                                    .cursor_pointer()
                                    .hover(|d| d.bg(cx.theme().accent))
                                    .child(node.name.clone())
                                    .on_click(cx.listener(move |page, _, w, cx| {
                                        page.registry_tree.selected = Some(i);
                                        for (side, line) in page.registry_tree.nodes[i]
                                            .lines
                                            .into_iter()
                                            .enumerate()
                                        {
                                            if let Some(line) = line {
                                                page.editors[side].update(cx, |s, cx| {
                                                    s.set_cursor_position(
                                                        Position::new(line, 0),
                                                        w,
                                                        cx,
                                                    )
                                                });
                                            }
                                        }
                                        page.status = page.registry_tree.nodes[i].name.clone();
                                        cx.notify();
                                    })),
                            )
                            .into_any_element()
                    })
                    .collect()
            }),
        )
        .size_full();
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .w(px(226.))
                    .border_r_1()
                    .border_color(cx.theme().border)
                    .child(list),
            )
            .child(editors.min_w_0())
    }
}

#[cfg(test)]
mod tests {
    use super::Tree;
    #[test]
    fn repeated_keys_include_later_script_operations() {
        let tree = Tree::build(&["[A]\nx=1\n[A]\nx=2\n".into(), "[a]\nx=1\n[a]\nx=3\n".into()]);
        assert!(tree.nodes[0].changed);
        assert_eq!(tree.nodes[0].lines, [Some(0), Some(0)]);
    }

    #[test]
    fn key_navigation_groups_case_variants_and_propagates_changes() {
        let mut tree = Tree::build(&[
            "[A\\B]\nx=1\n[A\\C]\ny=3\n[Z]\n".into(),
            "[a\\b]\nx=2\n[Z]\n".into(),
        ]);
        assert_eq!(tree.nodes.len(), 4);
        assert!(tree.nodes[0].changed && tree.nodes[1].changed);
        assert_eq!(tree.nodes[1].lines, [Some(0), Some(0)]);
        assert_eq!(tree.nodes[2].present, [true, false]);
        assert!(!tree.nodes[3].changed);
        tree.toggle(0);
        assert_eq!(tree.visible, [0, 3]);
        tree.toggle(0);
        assert_eq!(tree.visible, [0, 1, 2, 3]);
    }
}
