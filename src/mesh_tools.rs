//! Mesh edit state belongs to this window, never to the playback model.
mod jobs;
mod points;
mod uv;
use crate::{
    Shared,
    panels::*,
    session::{State, Tool},
};
use gtk::{Box as Panel, prelude::*};
use luma_core::*;
use luma_document::{
    Command,
    mesh::{self, Brush, Edit, WeightOp},
};
use std::collections::BTreeSet;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::Duration;

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Settings {
    target: Option<AttachmentId>,
    index: usize,
    previous: Option<usize>,
    pub(crate) locks: BTreeSet<BoneId>,
    pub(crate) mode: Brush,
    pub(crate) replace: Option<f64>,
    source: Option<AttachmentId>,
    partner: Option<BoneId>,
    selected_only: bool,
    dim_uv: bool,
}
impl Settings {
    pub(crate) fn pick(&mut self, id: AttachmentId, i: usize) {
        if self.target != Some(id) {
            self.previous = None;
        } else if self.index != i {
            self.previous = Some(self.index);
        }
        self.target = Some(id);
        self.index = i;
    }
    pub(crate) fn is_target(&self, id: AttachmentId) -> bool {
        self.target == Some(id)
    }
    pub(crate) fn selected(&self, id: AttachmentId, i: usize) -> bool {
        self.target == Some(id) && i == self.index
    }
}

pub(crate) fn inspector(panel: &Panel, st: &Shared, s: &State) {
    if !matches!(s.tool, Tool::Mesh | Tool::Paint) || s.clip.is_some() {
        return;
    }
    let rig = s.rig();
    if s.tool == Tool::Paint {
        brush_panel(panel, st, s);
    }
    let mut entries = Vec::new();
    let mut labels = Vec::new();
    let mut by_slot = std::collections::BTreeMap::<_, Vec<_>>::new();
    for a in &rig.attachments {
        by_slot.entry(a.slot).or_default().push(a);
    }
    for slot in &rig.slots {
        for a in by_slot.remove(&slot.id).unwrap_or_default() {
            let label = match a.shape {
                Shape::Mesh { .. } => "Mesh",
                Shape::Linked { .. } => "Link",
                Shape::Region { .. } => "Region",
                Shape::Path { .. } => "Path",
                Shape::Hit { .. } => "Hit area",
                Shape::Clip { .. } => "Mask",
                _ => continue,
            };
            entries.push((a, slot));
            labels.push(format!("{label}   {} / {}", slot.name, a.name));
        }
    }
    if entries.is_empty() {
        return;
    }
    title(panel, "SURFACE");
    let ids = entries.iter().map(|(a, _)| a.id).collect::<Vec<_>>();
    let n = entries
        .iter()
        .position(|(a, _)| Some(a.id) == s.mesh_settings.target)
        .or_else(|| {
            entries
                .iter()
                .position(|(a, slot)| slot.bone == s.bone && slot.attachment == Some(a.id))
        })
        .unwrap_or(0);
    let (a, slot) = entries[n];
    choice(panel, st, "Mesh attachment", &labels, n, move |s, i| {
        s.mesh_settings.pick(ids[i], 0);
        s.refresh();
        Ok(())
    });
    let id = a.id;
    if Some(id) != slot.attachment {
        let mut updated = slot.clone();
        updated.attachment = Some(id);
        button(panel, st, "Show in base slot", move |s| {
            s.apply(&[Command::PutSlot {
                rig: s.rig,
                slot: updated.clone(),
            }])
        });
    }
    if matches!(a.shape, Shape::Region { .. }) {
        region(panel, st, id);
    }
    if a.shape.control_points().is_some() {
        points::inspector(panel, st, s, a, slot.bone);
    }
    if let Shape::Linked {
        source,
        share_deform,
        ..
    } = a.shape
    {
        panel.append(&text(if share_deform {
            "Linked geometry and deformation"
        } else {
            "Linked geometry, independent deformation"
        }));
        button(panel, st, "Select source", move |s| {
            s.mesh_settings.pick(source, 0);
            s.refresh();
            Ok(())
        });
        button(panel, st, "Make independent copy", move |s| {
            run(s, id, Edit::Detach)
        });
    }
    if let Shape::Mesh {
        vertices, indices, ..
    } = &a.shape
    {
        let i = if s.mesh_settings.target == Some(id) {
            s.mesh_settings.index.min(vertices.len() - 1)
        } else {
            0
        };
        panel.append(&text(&format!(
            "{} vertices    {} triangles",
            vertices.len(),
            indices.len() / 3
        )));
        let count = vertices.len();
        field(panel, st, "Vertex", &(i + 1).to_string(), move |s, v| {
            let n = v.parse::<usize>().map_err(|_| "Enter vertex number")?;
            if !(1..=count).contains(&n) {
                return Err(format!("Select vertex 1 to {count}"));
            }
            s.mesh_settings.pick(id, n - 1);
            s.refresh();
            Ok(())
        });
        let v = &vertices[i];
        let vertex = v.id;
        for (label, p, uv) in [("Bind x, y", v.position, false), ("UV", v.uv, true)] {
            field(
                panel,
                st,
                label,
                &format!("{}, {}", p[0], p[1]),
                move |s, input| {
                    let (x, y) = input
                        .split_once(',')
                        .ok_or("Enter two numbers separated by a comma")?;
                    let point = [
                        x.trim().parse().map_err(|_| "Invalid first coordinate")?,
                        y.trim().parse().map_err(|_| "Invalid second coordinate")?,
                    ];
                    let mut a = s
                        .rig()
                        .attachments
                        .iter()
                        .find(|a| a.id == id)
                        .ok_or("Unknown mesh")?
                        .clone();
                    let Shape::Mesh { vertices, .. } = &mut a.shape else {
                        return Err("Choose a mesh".into());
                    };
                    let v = vertices
                        .iter_mut()
                        .find(|v| v.id == vertex)
                        .ok_or("Missing vertex")?;
                    if uv {
                        v.uv = point
                    } else {
                        v.position = point
                    }
                    s.apply(&[Command::PutAttachment {
                        rig: s.rig,
                        attachment: a,
                    }])?;
                    s.mesh_settings.pick(id, i);
                    Ok(())
                },
            );
        }
        if s.tool == Tool::Paint {
            weight_panel(panel, st, s, id, slot.bone, v, i);
        } else {
            uv::editor(panel, st, s, a, i);
            topology_panel(panel, st, s, id, vertices, indices, i);
            links(panel, st, s, id);
        }
    }
}

fn run(s: &mut State, id: AttachmentId, edit: Edit) -> Result<()> {
    if s.clip.is_some() {
        return Err("Choose Setup for mesh edits".into());
    }
    let interpolated = matches!(edit, Edit::Insert { .. } | Edit::Split { .. });
    s.apply(&[Command::EditMesh {
        rig: s.rig,
        attachment: id,
        edit,
    }])?;
    if interpolated {
        s.status="Interpolated UVs, weights and keyed offsets. Check animated poses for approximation error.".into();
    }
    Ok(())
}

fn input(panel: &Panel, label: &str, initial: &str) -> gtk::Entry {
    let line = row();
    let t = text(label);
    t.set_width_chars(10);
    line.append(&t);
    let entry = gtk::Entry::builder()
        .width_chars(5)
        .max_width_chars(18)
        .hexpand(true)
        .text(initial)
        .build();
    line.append(&entry);
    panel.append(&line);
    entry
}
fn parse<T: std::str::FromStr>(v: &gtk::Entry, label: &str) -> Result<T> {
    v.text()
        .trim()
        .parse()
        .map_err(|_| format!("Invalid {label}"))
}

fn region(panel: &Panel, st: &Shared, id: AttachmentId) {
    title(panel, "TRACE ALPHA");
    let threshold = input(panel, "Alpha 1…255", "16");
    let padding = input(panel, "Padding px", "1");
    let tolerance = input(panel, "Simplify px", "0.7");
    let limit = input(panel, "Vertex cap", "512");
    let trace = jobs::button(panel, st, "Trace image boundary", move |s| {
        Ok(Command::EditMesh {
            rig: s.rig,
            attachment: id,
            edit: Edit::Trace {
                threshold: parse(&threshold, "alpha threshold")?,
                padding: parse(&padding, "padding")?,
                tolerance: parse(&tolerance, "simplification")?,
                limit: parse(&limit, "vertex limit")?,
            },
        })
    });
    trace.set_tooltip_text(Some("One undoable conversion. Use zero simplification for pixel boundaries. Padding expands the mask inside the image."));
    title(panel, "GRID");
    let columns = input(panel, "Columns", "1");
    let rows = input(panel, "Rows", "1");
    jobs::button(panel, st, "Build grid", move |s| {
        let columns = parse(&columns, "columns")?;
        let rows = parse(&rows, "rows")?;
        Ok(Command::MeshGrid {
            rig: s.rig,
            attachment: id,
            columns,
            rows,
        })
    });
}
fn links(panel: &Panel, st: &Shared, s: &State, id: AttachmentId) {
    let assets = &s.doc.project().assets;
    if assets.is_empty() {
        return;
    }
    title(panel, "LINKED COPY");
    let names = assets.iter().map(|v| v.name.as_str()).collect::<Vec<_>>();
    let ids = assets.iter().map(|v| v.id).collect::<Vec<_>>();
    let picker = gtk::DropDown::from_strings(&names);
    panel.append(&picker);
    let name = input(
        panel,
        "Name",
        &format!("Variant {}", s.rig().attachments.len() + 1),
    );
    let share = gtk::CheckButton::with_label("Share deformation keys");
    share.set_active(true);
    panel.append(&share);
    button(panel, st, "Create and show link", move |s| {
        let new = AttachmentId::new();
        run(
            s,
            id,
            Edit::Link {
                id: new,
                name: name.text().trim().to_string(),
                asset: *ids
                    .get(picker.selected() as usize)
                    .ok_or("Select a texture")?,
                share_deform: share.is_active(),
                activate: true,
            },
        )?;
        s.mesh_settings.pick(new, 0);
        Ok(())
    });
}
fn adjacent(indices: &[u32], i: usize) -> Vec<usize> {
    indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|t| t.contains(&(i as u32)))
        .flatten()
        .filter(|&&j| j as usize != i)
        .map(|&j| j as usize)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}
fn topology_panel(
    panel: &Panel,
    st: &Shared,
    s: &State,
    id: AttachmentId,
    vertices: &[Vertex],
    indices: &[u32],
    i: usize,
) {
    let position = vertices[i].position;
    button(panel, st, "Move pivot to vertex", move |s| {
        run(s, id, Edit::Pivot { position })
    })
    .set_tooltip_text(Some(
        "Adjust this mesh and its links without moving art or changing deformation keys",
    ));
    title(panel, "TOPOLOGY");
    button(panel, st, "Reverse winding", move |s| {
        let mut attachment = s
            .rig()
            .attachments
            .iter()
            .find(|a| a.id == id)
            .ok_or("Unknown attachment")?
            .clone();
        let Shape::Mesh { indices, .. } = &mut attachment.shape else {
            return Err("Select a mesh".into());
        };
        for triangle in indices.as_chunks_mut::<3>().0 {
            triangle.swap(1, 2);
        }
        s.apply(&[Command::PutAttachment {
            rig: s.rig,
            attachment,
        }])
    })
    .set_tooltip_text(Some(
        "Reverse every triangle without changing its positions, UVs, weights or keys.",
    ));
    let a = vertices[i].id;
    let count = vertices.len();
    let distance = input(panel, "Weld radius", "0");
    distance.set_tooltip_text(Some(
        "Zero joins exact duplicates. A larger local radius snaps nearby vertices to the first match.",
    ));
    let warning = text("Snapping changes linked and animated poses.");
    warning.set_wrap(true);
    warning.set_ellipsize(gtk::pango::EllipsizeMode::None);
    warning.set_visible(false);
    panel.append(&warning);
    distance.connect_changed(move |entry| {
        warning.set_visible(entry.text().trim().parse::<f64>().is_ok_and(|v| v > 0.));
    });
    button(panel, st, "Weld duplicates", move |s| {
        let distance = parse(&distance, "weld radius")?;
        run(s, id, Edit::Weld { distance })?;
        let mesh = s
            .rig()
            .attachments
            .iter()
            .find(|v| v.id == id)
            .ok_or("Missing mesh")?;
        let Shape::Mesh { vertices, .. } = &mesh.shape else {
            return Err("Missing mesh".into());
        };
        let removed = count.saturating_sub(vertices.len());
        let selected = vertices
            .iter()
            .position(|v| v.id == a)
            .or_else(|| {
                vertices.iter().position(|v| {
                    let [x, y] = v.position;
                    (x - position[0]).hypot(y - position[1]) <= distance
                })
            })
            .unwrap_or(0);
        s.mesh_settings.pick(id, selected);
        s.mesh_settings.previous = None;
        let noun = if removed == 1 { "vertex" } else { "vertices" };
        s.status =
            format!("Welded {removed} duplicate {noun}. UVs, weights and keyed offsets preserved.");
        if distance > 0. {
            s.status
                .push_str(" Check snapped positions in animated poses.");
        }
        Ok(())
    })
    .set_tooltip_text(Some(
        "Merge duplicates only if UVs, weights and every keyed offset agree across all links.",
    ));
    let neighbors = adjacent(indices, i);
    if let Some(&first) = neighbors.first() {
        let j = if s.mesh_settings.target == Some(id) {
            s.mesh_settings
                .previous
                .filter(|j| neighbors.contains(j))
                .unwrap_or(first)
        } else {
            first
        };
        let edge = [a, vertices[j].id];
        let labels = neighbors
            .iter()
            .map(|v| format!("Edge  {}   to   {}", i + 1, v + 1))
            .collect::<Vec<_>>();
        choice(
            panel,
            st,
            "Selected edge",
            &labels,
            neighbors.iter().position(|&n| n == j).unwrap_or(0),
            move |s, n| {
                s.mesh_settings.pick(id, i);
                s.mesh_settings.previous = Some(neighbors[n]);
                s.refresh();
                Ok(())
            },
        );
        let line = row();
        button(&line, st, "Split edge", move |s| {
            run(
                s,
                id,
                Edit::Split {
                    edge,
                    fraction: 0.5,
                    vertex: VertexId::new(),
                },
            )?;
            s.mesh_settings.pick(id, count);
            Ok(())
        })
        .set_hexpand(true);
        button(&line, st, "Flip diagonal", move |s| {
            run(s, id, Edit::Flip { edge })
        })
        .set_hexpand(true);
        panel.append(&line);
        let faces = indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|t| t.contains(&(i as u32)) && t.contains(&(j as u32)))
            .collect::<Vec<_>>();
        for tri in faces {
            let ids = tri.map(|i| vertices[i as usize].id);
            button(
                panel,
                st,
                &format!(
                    "Insert in face   {} / {} / {}",
                    tri[0] + 1,
                    tri[1] + 1,
                    tri[2] + 1
                ),
                move |s| {
                    run(
                        s,
                        id,
                        Edit::Insert {
                            face: ids,
                            vertex: VertexId::new(),
                        },
                    )?;
                    s.mesh_settings.pick(id, count);
                    Ok(())
                },
            );
        }
    }
    let confirm = gtk::CheckButton::with_label("Discard this vertex’s weights and offsets");
    confirm.set_tooltip_text(Some(
        "Affects the source and all its links. Try Remove first to inspect affected keys.",
    ));
    panel.append(&confirm);
    button(panel, st, "Remove vertex", move |s| {
        run(
            s,
            id,
            Edit::Delete {
                vertex: a,
                discard_data: confirm.is_active(),
            },
        )?;
        s.mesh_settings.pick(id, i.min(count - 2));
        s.mesh_settings.previous = None;
        Ok(())
    });
    if let Some(hull) = boundary(indices, count) {
        let constraints = input(panel, "Diagonals", "");
        constraints.set_tooltip_text(Some("Optional vertex pairs such as 1,3 or 1,3 1,4. Existing interior edges will be replaced."));
        let ids = vertices.iter().map(|v| v.id).collect::<Vec<_>>();
        let hull = hull.into_iter().map(|j| ids[j]).collect::<Vec<_>>();
        jobs::button(panel, st, "Retriangulate hull", move |s| {
            let parse = |n: &str| {
                n.parse::<usize>()
                    .ok()
                    .and_then(|n| n.checked_sub(1))
                    .and_then(|n| ids.get(n))
                    .copied()
                    .ok_or("Invalid diagonal endpoint")
            };
            let mut edges = vec![];
            for pair in constraints.text().split_whitespace() {
                let (a, b) = pair
                    .split_once(',')
                    .ok_or("Use pairs such as 1,3 separated by spaces")?;
                edges.push([parse(a)?, parse(b)?]);
            }
            Ok(Command::EditMesh {
                rig: s.rig,
                attachment: id,
                edit: Edit::Rebuild {
                    hull: hull.clone(),
                    constraints: edges,
                },
            })
        });
    }
}
// Recover an oriented boundary only for one simple polygon without interior
// points. Complex surfaces keep their topology unless explicitly edited.
fn boundary(indices: &[u32], n: usize) -> Option<Vec<usize>> {
    if n > 1024 || indices.len() != 3 * n.checked_sub(2)? {
        return None;
    }
    let mut boundary = BTreeSet::new();
    for tri in indices.as_chunks::<3>().0 {
        for k in 0..3 {
            let edge = (tri[k] as usize, tri[(k + 1) % 3] as usize);
            if !boundary.remove(&(edge.1, edge.0)) {
                boundary.insert(edge);
            }
        }
    }
    if boundary.len() != n {
        return None;
    }
    let mut hull = vec![];
    let mut i = 0;
    while let Some(&edge) = boundary.range((i, 0)..=(i, usize::MAX)).next() {
        boundary.remove(&edge);
        hull.push(i);
        i = edge.1;
        if i == 0 {
            break;
        }
    }
    (i == 0 && hull.len() == n).then_some(hull)
}
fn brush_panel(panel: &Panel, st: &Shared, s: &State) {
    let modes = [Brush::Add, Brush::Subtract, Brush::Replace, Brush::Smooth];
    let labels = modes.map(|m| format!("{m:?}"));
    choice(
        panel,
        st,
        "Weight brush mode",
        &labels,
        modes
            .iter()
            .position(|&m| m == s.mesh_settings.mode)
            .unwrap_or(0),
        move |s, i| {
            s.mesh_settings.mode = modes[i];
            s.refresh();
            Ok(())
        },
    );
    if s.mesh_settings.mode == Brush::Replace {
        field(
            panel,
            st,
            "Target",
            &s.mesh_settings.replace.unwrap_or(1.).to_string(),
            |s, v| {
                let n = v.parse::<f64>().map_err(|_| "Invalid target")?;
                if !(0.0..=1.).contains(&n) {
                    return Err("Expected a target weight in [0,1]".into());
                }
                s.mesh_settings.replace = Some(n);
                Ok(())
            },
        );
    }
    let locked = s.mesh_settings.locks.contains(&s.bone);
    button(
        panel,
        st,
        &format!(
            "{}   {}",
            if locked { "Unlock" } else { "Lock" },
            s.bone().name
        ),
        move |s| {
            if locked {
                s.mesh_settings.locks.remove(&s.bone);
            } else {
                s.mesh_settings.locks.insert(s.bone);
            }
            s.refresh();
            Ok(())
        },
    );
    let names = s
        .rig()
        .bones
        .iter()
        .filter(|b| s.mesh_settings.locks.contains(&b.id))
        .map(|b| b.name.as_str())
        .collect::<Vec<_>>();
    if !names.is_empty() {
        let label = text(&format!("Locked   {}", names.join(", ")));
        label.set_tooltip_text(Some(&names.join(", ")));
        panel.append(&label);
        button(panel, st, "Unlock all", |s| {
            s.mesh_settings.locks.clear();
            s.refresh();
            Ok(())
        });
    }
}
pub(crate) fn has_locks(s: &State) -> bool {
    s.rig()
        .bones
        .iter()
        .any(|b| s.mesh_settings.locks.contains(&b.id))
}

fn locks(s: &State) -> BTreeSet<BoneId> {
    s.rig()
        .bones
        .iter()
        .filter(|b| s.mesh_settings.locks.contains(&b.id))
        .map(|b| b.id)
        .collect()
}
fn weights(s: &State, id: AttachmentId, vertex: VertexId, op: WeightOp) -> Result<Command> {
    let vertices = if s.mesh_settings.selected_only {
        BTreeSet::from([vertex])
    } else {
        BTreeSet::new()
    };
    Ok(Command::EditMesh {
        rig: s.rig,
        attachment: id,
        edit: Edit::Weights {
            vertices,
            locked: locks(s),
            operation: op,
        },
    })
}
fn weight_panel(
    panel: &Panel,
    st: &Shared,
    s: &State,
    id: AttachmentId,
    owner: BoneId,
    v: &Vertex,
    i: usize,
) {
    let vertex = v.id;
    title(panel, "VERTEX INFLUENCES");
    let value =
        v.weights
            .get(&s.bone)
            .copied()
            .unwrap_or(if v.weights.is_empty() && owner == s.bone {
                1.
            } else {
                0.
            });
    field(panel, st, "Weight", &value.to_string(), move |s, v| {
        let value = v.parse().map_err(|_| "Enter a weight")?;
        run(
            s,
            id,
            Edit::Weights {
                vertices: BTreeSet::from([vertex]),
                locked: locks(s),
                operation: WeightOp::Set {
                    bone: s.bone,
                    value,
                },
            },
        )?;
        s.mesh_settings.pick(id, i);
        Ok(())
    });
    for (bone, weight) in &v.weights {
        if let Ok(b) = s.rig().bone(*bone) {
            let bone = *bone;
            button(
                panel,
                st,
                &format!("{}    {:.2}%", b.name, weight * 100.),
                move |s| {
                    s.mesh_settings.pick(id, i);
                    s.select(bone);
                    Ok(())
                },
            );
        }
    }
    if let Some(j) = s
        .mesh_settings
        .previous
        .filter(|&j| s.mesh_settings.target == Some(id) && j != i)
    {
        button(
            panel,
            st,
            &format!("Copy weights from vertex {}", j + 1),
            move |s| {
                let a = s
                    .rig()
                    .attachments
                    .iter()
                    .find(|a| a.id == id)
                    .ok_or("Missing mesh")?;
                let Shape::Mesh { vertices, .. } = &a.shape else {
                    return Err("Select an independent mesh".into());
                };
                let source = vertices.get(j).ok_or("Select a valid source")?.id;
                run(
                    s,
                    id,
                    Edit::Weights {
                        vertices: BTreeSet::from([vertex]),
                        locked: locks(s),
                        operation: WeightOp::Copy { vertex: source },
                    },
                )
            },
        );
    }
    title(panel, "WEIGHT TOOLS");
    let selected = s
        .rig()
        .bones
        .iter()
        .filter(|b| s.is_selected(b.id))
        .map(|b| b.id)
        .collect::<Vec<_>>();
    let count = selected.len();
    let label = format!("Auto bind to {count} selected bones");
    let bind = jobs::button(panel, st, &label, move |s| {
        if has_locks(s) {
            return Err("Unlock all influences before replacing this binding".into());
        }
        Ok(Command::Bind {
            rig: s.rig,
            attachment: id,
            bones: selected.clone(),
        })
    });
    bind.set_tooltip_text(Some("Recompute the entire surface from segment distances. Replaces current weights in one undo step."));

    let scope = ["Entire surface".to_owned(), "Selected vertex".to_owned()];
    choice(
        panel,
        st,
        "Weight editing scope",
        &scope,
        usize::from(s.mesh_settings.selected_only),
        |s, n| {
            s.mesh_settings.selected_only = n == 1;
            s.refresh();
            Ok(())
        },
    );
    let line = row();
    jobs::button(&line, st, "Smooth", move |s| {
        weights(
            s,
            id,
            vertex,
            WeightOp::Smooth {
                strength: s.strength,
            },
        )
    })
    .set_hexpand(true);
    jobs::button(&line, st, "Reset", move |s| {
        weights(s, id, vertex, WeightOp::Reset)
    })
    .set_hexpand(true);
    panel.append(&line);
    jobs::button(panel, st, "Normalize weights", move |s| {
        weights(s, id, vertex, WeightOp::Normalize)
    });
    let epsilon = input(panel, "Threshold", "0.01");
    let max = input(panel, "Max bones", "4");
    jobs::button(panel, st, "Prune influences", move |s| {
        weights(
            s,
            id,
            vertex,
            WeightOp::Prune {
                epsilon: parse(&epsilon, "threshold")?,
                max: parse(&max, "bone count")?,
            },
        )
    });
    let partners = s
        .rig()
        .bones
        .iter()
        .filter(|b| b.id != s.bone)
        .collect::<Vec<_>>();
    let distance = input(panel, "Distance", "0.1");
    if !partners.is_empty() {
        let names = partners.iter().map(|b| b.name.clone()).collect::<Vec<_>>();
        let ids = partners.iter().map(|b| b.id).collect::<Vec<_>>();
        let which = ids
            .iter()
            .position(|id| Some(*id) == s.mesh_settings.partner)
            .unwrap_or(0);
        let second = ids[which];
        title(panel, "INFLUENCE PAIR");
        choice(panel, st, "Second influence", &names, which, move |s, n| {
            s.mesh_settings.partner = Some(ids[n]);
            s.refresh();
            Ok(())
        });
        let line = row();
        jobs::button(&line, st, "Swap", move |s| {
            weights(
                s,
                id,
                vertex,
                WeightOp::Swap {
                    first: s.bone,
                    second,
                },
            )
        })
        .set_hexpand(true);
        let d = distance.clone();
        jobs::button(&line, st, "Mirror X", move |s| {
            weights(
                s,
                id,
                vertex,
                WeightOp::Mirror {
                    first: s.bone,
                    second,
                    distance: parse(&d, "distance")?,
                },
            )
        })
        .set_hexpand(true);
        panel.append(&line);
    }
    let sources = s
        .rig()
        .attachments
        .iter()
        .filter(|a| a.id != id && matches!(a.shape, Shape::Mesh { .. }))
        .collect::<Vec<_>>();
    if !sources.is_empty() {
        let ids = sources.iter().map(|a| a.id).collect::<Vec<_>>();
        let which = ids
            .iter()
            .position(|id| Some(*id) == s.mesh_settings.source)
            .unwrap_or(0);
        let source = ids[which];
        title(panel, "NEAREST SOURCE");
        let names = sources.iter().map(|a| a.name.clone()).collect::<Vec<_>>();
        choice(
            panel,
            st,
            "Weight transfer source",
            &names,
            which,
            move |s, n| {
                s.mesh_settings.source = Some(ids[n]);
                s.refresh();
                Ok(())
            },
        );
        let line = row();
        let d = distance.clone();
        jobs::button(&line, st, "Transfer", move |s| {
            weights(
                s,
                id,
                vertex,
                WeightOp::Transfer {
                    source,
                    distance: parse(&d, "distance")?,
                },
            )
        })
        .set_hexpand(true);
        jobs::button(&line, st, "Weld pair", move |s| {
            weights(
                s,
                id,
                vertex,
                WeightOp::Weld {
                    source,
                    distance: parse(&distance, "distance")?,
                },
            )
        })
        .set_hexpand(true);
        panel.append(&line);
    }
}

#[cfg(test)]
pub(crate) fn native_actions(find: fn(&gtk::Widget, &str) -> Option<gtk::Button>, pump: fn()) {
    let mut s = State::new(luma_document::demo(), 0, None).unwrap();
    s.select_clip(None);
    s.tool = Tool::Mesh;
    let st = std::rc::Rc::new(std::cell::RefCell::new(s));
    let panel = column();
    for (i, (tool, label)) in [
        (Tool::Mesh, "Trace image boundary"),
        (Tool::Paint, "Auto bind to 1 selected bones"),
        (Tool::Paint, "Smooth"),
        (Tool::Mesh, "Split edge"),
        (Tool::Mesh, "Create and show link"),
        (Tool::Mesh, "Make independent copy"),
    ]
    .into_iter()
    .enumerate()
    {
        st.borrow_mut().tool = tool;
        clear(&panel);
        inspector(&panel, &st, &st.borrow());
        let b = find(panel.as_ref(), label).unwrap_or_else(|| panic!("Missing {label}"));
        assert!(b.is_sensitive());
        b.emit_clicked();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while st.borrow().job.is_some() {
            assert!(std::time::Instant::now() < deadline);
            pump();
        }
        let s = st.borrow();
        assert_eq!(s.doc.revision(), i as u64 + 1, "{label}   {}", s.status);
        s.pose(0).unwrap();
    }

    let mut project = luma_document::demo();
    let attachment = &mut project.rigs[0].attachments[0];
    let id = attachment.id;
    let Shape::Mesh {
        vertices, indices, ..
    } = &mut attachment.shape
    else {
        panic!()
    };
    let initial = vertices.len();
    vertices.push(Vertex {
        id: VertexId::new(),
        ..vertices[0].clone()
    });
    indices[0] = initial as u32;
    let mut s = State::new(project, 0, None).unwrap();
    s.select_clip(None);
    s.tool = Tool::Mesh;
    s.mesh_settings.pick(id, initial);
    let st = std::rc::Rc::new(std::cell::RefCell::new(s));
    clear(&panel);
    inspector(&panel, &st, &st.borrow());
    find(panel.as_ref(), "Weld duplicates")
        .unwrap()
        .emit_clicked();
    let s = st.borrow();
    assert_eq!(s.doc.revision(), 1, "{}", s.status);
    assert!(s.mesh_settings.selected(id, 0));
    s.pose(0).unwrap();
}
