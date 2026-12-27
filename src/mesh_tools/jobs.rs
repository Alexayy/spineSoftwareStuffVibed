//! Compute geometry on an isolated document. Only submit the changed surfaces.
use super::*;
use std::{rc::Rc, sync::atomic::AtomicU8, time::Instant};

#[derive(PartialEq)]
struct Context {
    project: ProjectId,
    revision: u64,
    rig: RigId,
    bone: BoneId,
    settings: Settings,
    extra: BTreeSet<BoneId>,
    locked: BTreeSet<BoneId>,
    skins: Vec<SkinId>,
    tool: Tool,
    strength: f64,
}

impl Context {
    fn capture(s: &State) -> Result<Self> {
        if !matches!(s.tool, Tool::Mesh | Tool::Paint)
            || s.clip.is_some()
            || s.drag.is_some()
            || s.preview.is_some()
            || !s.staged.is_empty()
        {
            return Err("Finish the active edit and return to Setup first".into());
        }
        Ok(Self {
            project: s.doc.project().id,
            revision: s.doc.revision(),
            rig: s.rig,
            bone: s.bone,
            settings: s.mesh_settings.clone(),
            extra: s.view.extra.clone(),
            locked: s.view.locked.clone(),
            skins: s.active_skins(),
            tool: s.tool,
            strength: s.strength,
        })
    }

    fn publish(&self, s: &mut State, proposal: Proposal, stop: &AtomicBool) -> Result<()> {
        check(stop)?;
        if Self::capture(s)? != *self {
            return Err("Setup or selection changed. Discarded geometry result.".into());
        }
        s.doc.apply(self.revision, &proposal.commands, false)?;
        s.normalize();
        if let Some(id) = proposal.converted {
            s.mesh_settings.pick(id, 0);
            s.tool = Tool::Mesh;
        }
        Ok(())
    }
}

struct Proposal {
    commands: Vec<Command>,
    converted: Option<AttachmentId>,
}

fn check(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::Relaxed) {
        return Err("Geometry edit cancelled".into());
    }
    Ok(())
}

fn compute(
    project: Project,
    revision: u64,
    command: Command,
    stop: &AtomicBool,
    phase: &AtomicU8,
) -> Result<Proposal> {
    check(stop)?;
    // Restrict this path to commands that never rewrite deformation keys.
    let (rig, id, converted, pair) = match &command {
        Command::MeshGrid {
            rig, attachment, ..
        }
        | Command::EditMesh {
            rig,
            attachment,
            edit: Edit::Trace { .. },
        } => (*rig, *attachment, true, None),
        Command::Bind {
            rig, attachment, ..
        }
        | Command::EditMesh {
            rig,
            attachment,
            edit: Edit::Rebuild { .. },
        } => (*rig, *attachment, false, None),
        Command::EditMesh {
            rig,
            attachment,
            edit: Edit::Weights { operation, .. },
        } => {
            let pair = match operation {
                WeightOp::Weld { source, .. } => Some(*source),
                _ => None,
            };
            (*rig, *attachment, false, pair)
        }
        _ => return Err("Unsupported background edit".into()),
    };
    let mut draft = luma_document::Document::new(project, revision)?;
    check(stop)?;
    phase.store(1, Ordering::Relaxed);
    let mut next = draft.apply(revision, &[command], true)?;
    check(stop)?;
    phase.store(2, Ordering::Relaxed);
    let data = next
        .rigs
        .iter_mut()
        .find(|r| r.id == rig)
        .ok_or("Missing rig")?;
    let mut commands = Vec::new();
    for desired in std::iter::once(id).chain(pair) {
        let i = data
            .attachments
            .iter()
            .position(|a| a.id == desired)
            .ok_or("Missing attachment")?;
        commands.push(Command::PutAttachment {
            rig,
            attachment: data.attachments.swap_remove(i),
        });
    }
    Ok(Proposal {
        commands,
        converted: converted.then_some(id),
    })
}

pub(super) fn button(
    panel: &Panel,
    st: &Shared,
    label: &str,
    make: impl Fn(&State) -> Result<Command> + 'static,
) -> gtk::Button {
    let weak = Rc::downgrade(st);
    let name = label.to_owned();
    crate::panels::button(panel, st, label, move |s| {
        if s.job.is_some() {
            return Err("Finish the current operation first".into());
        }
        let ctx = Context::capture(s)?;
        let command = make(s)?;
        let project = s.doc.project().clone();
        let revision = ctx.revision;
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let phase = Arc::new(AtomicU8::new(0));
        let progress = phase.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("luma-geometry".into())
            .spawn(move || {
                let _ = tx.send(compute(project, revision, command, &stop, &progress));
            })
            .map_err(|e| e.to_string())?;
        s.job = Some(cancel.clone());
        s.status = format!("{name}   1/3   Checking setup   Escape cancels");
        s.redraw = true;
        let weak = weak.clone();
        let label = name.clone();
        let start = Instant::now();
        let mut last = (0, 0, false);
        use gtk::glib::ControlFlow::{Break, Continue};
        gtk::glib::timeout_add_local(Duration::from_millis(35), move || {
            let Some(shared) = weak.upgrade() else {
                cancel.store(true, Ordering::Relaxed);
                return Break;
            };
            let Ok(mut s) = shared.try_borrow_mut() else {
                return Continue;
            };
            if !s.job.as_ref().is_some_and(|j| Arc::ptr_eq(j, &cancel)) {
                cancel.store(true, Ordering::Relaxed);
                return Break;
            }
            let result = match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    let i = phase.load(Ordering::Relaxed) as usize;
                    let secs = start.elapsed().as_secs();
                    let cancelled = cancel.load(Ordering::Relaxed);
                    if last != (i, secs, cancelled) {
                        last = (i, secs, cancelled);
                        let step = ["Checking setup", "Computing geometry", "Preparing changes"][i];
                        s.status = if cancelled {
                            format!("Cancelling {label}   {secs}s")
                        } else {
                            format!("{label}   {}/3   {step}   {secs}s   Escape cancels", i + 1)
                        };
                        s.redraw = true;
                    }
                    return Continue;
                }
                Err(_) => Err("Geometry worker stopped".into()),
                Ok(result) => result,
            };
            s.job = None;
            // A refresh while busy may have replaced the document title.
            s.refresh();
            if cancel.load(Ordering::Relaxed) {
                s.status = format!("{label} cancelled");
            } else {
                s.action(|s| {
                    ctx.publish(s, result?, &cancel)?;
                    s.status = format!("{label} complete. Undo to revert.");
                    Ok(())
                });
            }
            Break
        });
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> Result<(State, Command)> {
        let mut s = State::new(luma_document::demo(), 0, None)?;
        s.select_clip(None);
        s.tool = Tool::Mesh;
        let attachment = s.rig().attachments[0].id;
        s.mesh_settings.pick(attachment, 0);
        let bind = Command::Bind {
            rig: s.rig,
            attachment,
            bones: vec![s.bone],
        };
        Ok((s, bind))
    }
    fn prepare(s: &State, command: Command) -> Result<Proposal> {
        let phase = AtomicU8::new(0);
        let proposal = compute(
            s.doc.project().clone(),
            s.doc.revision(),
            command,
            &AtomicBool::new(false),
            &phase,
        )?;
        assert_eq!(phase.load(Ordering::Relaxed), 2);
        Ok(proposal)
    }

    #[test]
    fn binding_and_pair_weld_match_direct_commands_and_undo() -> Result<()> {
        let (mut s, bind) = setup()?;
        let source = s
            .rig()
            .attachments
            .iter()
            .find(|a| matches!(a.shape, Shape::Region { .. }))
            .unwrap()
            .id;
        s.apply(&[Command::MeshGrid {
            rig: s.rig,
            attachment: source,
            columns: 1,
            rows: 1,
        }])?;
        let attachment = &s.rig().attachments[0];
        let Shape::Mesh { vertices, .. } = &attachment.shape else {
            panic!()
        };
        let weld = Command::EditMesh {
            rig: s.rig,
            attachment: attachment.id,
            edit: Edit::Weights {
                vertices: BTreeSet::from([vertices[0].id]),
                locked: BTreeSet::new(),
                operation: WeightOp::Weld {
                    source,
                    distance: 10000.,
                },
            },
        };
        for (cmd, count) in [(bind, 1), (weld, 2)] {
            let old = s.doc.project().clone();
            let ctx = Context::capture(&s)?;
            let expected = s
                .doc
                .apply(ctx.revision, std::slice::from_ref(&cmd), true)?;
            let proposal = prepare(&s, cmd)?;
            assert_eq!(proposal.commands.len(), count);
            ctx.publish(&mut s, proposal, &AtomicBool::new(false))?;
            assert_eq!(s.doc.project(), &expected);
            s.history(false)?;
            assert_eq!(s.doc.project(), &old);
        }
        Ok(())
    }

    #[test]
    fn cancellation_and_stale_results_preserve_the_live_document() -> Result<()> {
        let (mut s, cmd) = setup()?;
        let ctx = Context::capture(&s)?;
        let stop = AtomicBool::new(true);
        assert!(
            compute(
                s.doc.project().clone(),
                0,
                cmd.clone(),
                &stop,
                &AtomicU8::new(0)
            )
            .is_err()
        );
        let proposal = prepare(&s, cmd.clone())?;
        assert!(ctx.publish(&mut s, proposal, &stop).is_err());
        stop.store(false, Ordering::Relaxed);
        let proposal = prepare(&s, cmd.clone())?;
        s.mesh_settings.index = 1;
        assert!(ctx.publish(&mut s, proposal, &stop).is_err());
        assert_eq!(s.doc.revision(), 0);
        s.mesh_settings.index = 0;
        let proposal = prepare(&s, cmd)?;
        s.apply(&[Command::AddClip {
            rig: s.rig,
            clip: Clip::new("Pending geometry", FRAME),
        }])?;
        let live = s.doc.project().clone();
        assert!(ctx.publish(&mut s, proposal, &stop).is_err());
        assert_eq!(s.doc.project(), &live);
        assert_eq!(s.doc.revision(), 1);
        Ok(())
    }
}
