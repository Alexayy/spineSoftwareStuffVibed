use super::*;
const LEFT: i32 = 204;
const RIGHT: i32 = 190;
const TOP: i32 = 50;
const FOOT: i32 = 111;
const INK: u32 = 0x10161f;
const PANEL: u32 = 0x19222e;
const LIGHT: u32 = 0xf0f5fc;
const MUTED: u32 = 0xa0aec1;
const MINT: u32 = 0x63e9c0;
const GOLD: u32 = 0xffbb61;
const TABS: [(usize, &str); 11] = [
    (PLAY, "Play"),
    (PREV, "Previous"),
    (NEXT, "Next"),
    (NEW_CLIP, "New clip"),
    (KEY, "Set key"),
    (EASE, "Curve"),
    (BONES, "Bones"),
    (GRAPH, "Graph"),
    (PAINT, "Paint"),
    (FIT, "Fit"),
    (SAVE, "Save"),
];

impl Editor {
    pub(super) fn check_frame(&mut self, hwnd: Handle) -> Result<()> {
        Surface::offscreen(hwnd, |g, w, h| {
            self.draw(g, w, h)?;
            g.check_pixel(0, 0, INK)?;
            g.check_pixel(0, h - 8, PANEL)
        })
    }
    pub(super) fn draw(&mut self, g: &Surface, w: i32, h: i32) -> Result<()> {
        g.rect(0, 0, w, h, INK);
        if w < 650 || h < 385 {
            g.text(14, 12, w, "Enlarge the window to edit your scene.", MUTED);
            return Ok(());
        }
        let (vw, vh) = (w - LEFT - RIGHT, h - TOP - FOOT);
        let dock = self.dock(vh);
        let result = self.viewport(g, vw, vh - dock);
        if dock > 0 {
            self.draw_graph(g, vw, h - FOOT - dock, dock);
        }
        if let Err(e) = &result {
            g.text(LEFT + 10, TOP + 10, vw - 20, e, GOLD);
        }
        g.rect(0, 0, w, TOP, INK);
        g.rect(0, TOP, LEFT, vh, PANEL);
        g.rect(w - RIGHT, TOP, RIGHT, vh, PANEL);
        g.rect(0, h - FOOT, w, FOOT, INK);
        let s = &self.scene;
        let r = s.rig();
        let right = w - RIGHT + 14;
        g.text(
            16,
            13,
            180,
            if self.session.is_some() {
                "LUMA     /     LIVE"
            } else {
                "LUMA     /     STUDIO"
            },
            MINT,
        );
        let tw = (w - LEFT - 6) / TABS.len() as i32;
        for (i, (id, label)) in TABS.iter().enumerate() {
            let x = LEFT + i as i32 * tw;
            let selected = (*id == PLAY && self.playing)
                || (*id == BONES && self.overlay)
                || (*id == PAINT && self.painting)
                || (*id == GRAPH && self.graph);
            g.rect(x, 9, tw - 5, 31, if selected { 0x22504d } else { 0x263342 });
            g.text(
                x + 8,
                13,
                tw - 13,
                if *id == PLAY && self.playing {
                    "Pause"
                } else {
                    label
                },
                if selected { MINT } else { LIGHT },
            );
        }
        g.text(
            14,
            TOP + 8,
            LEFT - 24,
            &format!("RIG     /     {}", r.name),
            MUTED,
        );
        self.scroll = self.scroll.min(r.bones.len().saturating_sub(1));
        for (row, b) in r
            .bones
            .iter()
            .skip(self.scroll)
            .take(((vh - 43) / 26) as usize)
            .enumerate()
        {
            let y = TOP + 38 + row as i32 * 26;
            let selected = self.scroll + row == s.bone;
            if selected {
                g.rect(6, y, LEFT - 12, 25, 0x224745);
                g.rect(6, y, 3, 25, MINT);
            }
            let x = if b.parent.is_some() { 29 } else { 16 };
            g.text(
                x,
                y + 1,
                LEFT - x - 12,
                &b.name,
                if selected { MINT } else { LIGHT },
            );
        }
        g.text(
            right,
            TOP + 8,
            RIGHT - 25,
            if s.clip.is_some() {
                "ANIMATE    /    OFFSET"
            } else {
                "SETUP    /    LOCAL"
            },
            MUTED,
        );
        g.text(right, TOP + 36, RIGHT - 22, &s.bone().name, MINT);
        for (i, c) in Channel::ALL.iter().enumerate() {
            let y = TOP + 70 + i as i32 * 30;
            if i == self.channel {
                g.rect(right - 6, y, 3, 23, MINT);
            }
            g.text(
                right,
                y,
                65,
                &format!("{c:?}"),
                if i == self.channel { MINT } else { MUTED },
            );
            g.text(right + 60, y, 55, &format!("{:.2}", s.value(*c)), LIGHT);
            for (j, sign) in ["−", "+"].iter().enumerate() {
                let x = right + 114 + 26 * j as i32;
                g.rect(x, y, 23, 23, 0x2c3949);
                g.text(x + 6, y, 17, sign, LIGHT);
            }
        }
        let ease = match s.curve {
            Curve::Step => "Stepped",
            Curve::Linear => "Linear",
            Curve::Bezier { .. } => "Smooth",
        };
        if vh >= 340 {
            g.text(
                right,
                TOP + 290,
                RIGHT - 18,
                &format!("New keys    {ease}"),
                GOLD,
            );
            let skin = r
                .skins
                .iter()
                .find(|v| Some(v.id) == s.skin)
                .map_or("Default", |v| v.name.as_str());
            g.text(
                right,
                TOP + 318,
                RIGHT - 18,
                &format!("Skin    {skin}"),
                MUTED,
            );
        }
        if vh >= 405 {
            g.rect(right - 6, TOP + 350, RIGHT - 16, 51, 0x243343);
            g.text(
                right,
                TOP + 352,
                RIGHT - 24,
                &format!(
                    "LAYER   [ {} / {} ]",
                    if r.slots.is_empty() { 0 } else { s.slot + 1 },
                    r.slots.len()
                ),
                MUTED,
            );
            g.text(
                right,
                TOP + 376,
                RIGHT - 22,
                s.slot().map_or("Import artwork", |a| a.name.as_str()),
                MINT,
            );
        }
        if vh >= 460 {
            if self.painting {
                g.text(
                    right,
                    TOP + 411,
                    RIGHT - 22,
                    &format!(
                        "{:?}   {}px   {:.0}%",
                        self.brush,
                        self.radius,
                        self.strength * 100.
                    ),
                    GOLD,
                );
            } else if let Some(c) = r.constraints.get(self.constraint) {
                g.text(
                    right,
                    TOP + 411,
                    RIGHT - 22,
                    &format!("Constraint   {}", c.name),
                    GOLD,
                );
            }
            g.text(
                right,
                TOP + 436,
                RIGHT - 22,
                &format!("Export   {} × {}px", s.frames, s.size),
                MUTED,
            );
        }
        let y = h - FOOT;
        g.text(
            14,
            y + 11,
            LEFT - 20,
            s.clip().map_or("Setup pose", |c| c.name.as_str()),
            LIGHT,
        );
        g.text(
            14,
            y + 39,
            LEFT - 20,
            &format!(
                "{:.3} / {:.3} s",
                s.tick as f64 / TICKS_PER_SECOND as f64,
                s.duration() as f64 / TICKS_PER_SECOND as f64
            ),
            MINT,
        );
        let tx = |t: i64| {
            LEFT + ((w - LEFT - 24) as f64 * t as f64 / s.duration().max(1) as f64).round() as i32
        };
        g.rect(LEFT, y + 35, w - LEFT - 24, 26, 0x253141);
        for i in 0..=8 {
            let t = s.duration() * i / 8;
            let x = tx(t);
            g.rect(x, y + 28, 1, 32, 0x49586c);
            g.text(
                (x - 5).min(w - 45),
                y + 5,
                45,
                &format!("{:.0}", t as f64 * 24. / TICKS_PER_SECOND as f64),
                MUTED,
            );
        }
        if let Some(c) = s.clip() {
            for track in &c.tracks {
                if matches!(track.target,Target::Bone{bone,..} if bone==s.bone().id) {
                    for k in &track.keys {
                        g.rect(tx(k.tick) - 4, y + 43, 8, 9, GOLD);
                    }
                }
            }
        }
        g.rect(tx(s.tick) - 1, y + 24, 3, 44, MINT);
        g.rect(0, h - 33, w, 33, PANEL);
        g.text(14,h-28,w-150,if self.status.is_empty(){"Space   Play       K   Key bone       H   Overlays       F   Fit       MMB   Pan       Wheel   Zoom"}else{&self.status},MUTED);
        g.text(
            w - 122,
            h - 28,
            110,
            &format!("REV    {}", s.doc.revision()),
            MINT,
        );
        result
    }
    fn viewport(&mut self, g: &Surface, w: i32, h: i32) -> Result<()> {
        let s = &mut self.scene;
        let cam = s.fit(w as u32, h as u32)?;
        let pose = if let Some(Gesture::Bone { start, end, tip }) = self.gesture
            && start != end
        {
            s.preview_drag(start, end, tip)?
        } else {
            s.pose()?
        };
        let factor = (1280. / w as f64).min(960. / h as f64).min(1.);
        let image = luma_io::render(
            s.doc.project(),
            &pose,
            Camera {
                width: (w as f64 * factor).round() as u32,
                height: (h as f64 * factor).round() as u32,
                zoom: cam.zoom * factor,
                ..cam
            },
        )?;
        g.picture(LEFT, TOP, w, h, image);
        let screen = |p| {
            let [x, y] = cam.screen(p);
            (
                x.clamp(-100000., 100000.) as i32 + LEFT,
                y.clamp(-100000., 100000.) as i32 + TOP,
            )
        };
        if self.painting
            && let Ok(slot) = s.slot()
            && let Some(draw) = pose.draws.iter().find(|d| d.slot == slot.id)
        {
            let draft = if let Some(Gesture::Stroke(st)) = &self.gesture {
                Some(st.preview()?)
            } else {
                None
            };
            let source = draft
                .as_ref()
                .or_else(|| s.rig().attachments.iter().find(|a| a.id == draw.attachment));
            if let Some(Attachment {
                shape: Shape::Mesh { vertices, .. },
                ..
            }) = source
            {
                for &[a, b, c] in draw.indices.as_chunks::<3>().0 {
                    for (i, j) in [(a, b), (b, c), (c, a)] {
                        g.line(
                            screen(draw.vertices[i as usize]),
                            screen(draw.vertices[j as usize]),
                            1,
                            0x7cabc3,
                        );
                    }
                }
                for (&p, v) in draw.vertices.iter().zip(vertices) {
                    let weight = v.weights.get(&s.bone().id).copied().unwrap_or(
                        if v.weights.is_empty() && s.bone().id == slot.bone {
                            1.
                        } else {
                            0.
                        },
                    );
                    let (x, y) = screen(p);
                    g.rect(x - 4, y - 4, 9, 9, INK);
                    g.rect(
                        x - 3,
                        y - 3,
                        7,
                        7,
                        ((65. + 190. * weight) as u32) << 16
                            | (165 << 8)
                            | (248. - 190. * weight) as u32,
                    );
                }
            }
            if let Some(Gesture::Stroke(st)) = &self.gesture {
                let circle = |i: i32| {
                    let a = f64::from(i) * std::f64::consts::TAU / 36.;
                    (
                        LEFT + (st.previous[0] + self.radius * a.cos()) as i32,
                        TOP + (st.previous[1] + self.radius * a.sin()) as i32,
                    )
                };
                for i in 0..36 {
                    g.line(circle(i), circle(i + 1), 1, LIGHT);
                }
            }
        }
        if self.overlay && !self.painting {
            for b in &s.rig().bones {
                let m = pose.world[&b.id];
                let a = screen([m.x, m.y]);
                let z = screen(m.point([b.length, 0.]));
                let active = b.id == s.bone().id;
                let c = if active { GOLD } else { MINT };
                g.line(a, z, 4, INK);
                g.line(a, z, 2, c);
                g.rect(a.0 - 4, a.1 - 4, 9, 9, INK);
                g.rect(a.0 - 3, a.1 - 3, 7, 7, c);
                if active {
                    g.rect(z.0 - 3, z.1 - 3, 7, 7, c);
                }
            }
        }
        if let Some(Gesture::Bone { start, end, .. }) = self.gesture {
            g.line(screen(start), screen(end), 2, GOLD);
        }
        Ok(())
    }
    pub(super) fn mouse(&mut self, h: Handle, msg: u32, w: usize, l: isize) -> Result<()> {
        let mut r = Rect::default();
        unsafe {
            GetClientRect(h, &mut r);
        }
        let dpi = unsafe { GetDpiForWindow(h) } as i32;
        r.right = logical(r.right, dpi);
        r.bottom = logical(r.bottom, dpi);
        if (msg == 514 && matches!(self.gesture, Some(Gesture::Pan(..))))
            || (msg == 520 && !matches!(self.gesture, Some(Gesture::Pan(..))))
        {
            return Ok(());
        }
        if r.right < 650 || r.bottom < 385 {
            if self.gesture.take().is_some() {
                unsafe {
                    ReleaseCapture();
                }
            }
            return Ok(());
        }
        let mut point = [l as i16 as i32, (l >> 16) as i16 as i32];
        if msg == 522 {
            unsafe {
                ScreenToClient(h, point.as_mut_ptr());
            }
        }
        let [x, y] = point.map(|v| logical(v, dpi));
        let bottom = r.bottom - FOOT;
        let dock = self.dock(bottom - TOP);
        let graph_top = bottom - dock;
        let graph_point = [(x - LEFT - 12) as f64, (y - graph_top - 30) as f64];
        let camera = self
            .scene
            .fit((r.right - LEFT - RIGHT) as u32, (graph_top - TOP) as u32)?;
        let position = [(x - LEFT) as f64, (y - TOP) as f64];
        let p = camera.world(position);
        if msg == 522 {
            if self.gesture.is_some() {
                return Ok(());
            }
            let up = (w >> 16) as i16 > 0;
            if x < LEFT {
                self.scroll = if up {
                    self.scroll.saturating_sub(3)
                } else {
                    (self.scroll + 3).min(self.scene.rig().bones.len() - 1)
                };
            } else {
                let mut zoomed = camera;
                zoomed.zoom = (camera.zoom * if up { 1.15 } else { 1. / 1.15 }).clamp(0.0001, 100.);
                let q = zoomed.world(position);
                for i in 0..2 {
                    zoomed.center[i] += p[i] - q[i];
                }
                self.scene.camera = Some(zoomed);
            }
            return Ok(());
        }
        if msg == 513 || msg == 519 {
            if self.gesture.is_some() {
                return Ok(());
            }
            if msg == 519 {
                self.gesture = Some(Gesture::Pan(x, y, camera));
            } else if y < TOP {
                if x >= LEFT {
                    let tab = (x - LEFT) / ((r.right - LEFT - 6) / TABS.len() as i32);
                    if let Some(&(id, _)) = TABS.get(tab as usize) {
                        return self.action(h, id);
                    }
                }
                return Ok(());
            } else if y >= bottom {
                if x < LEFT {
                    return self.action(h, NEXT);
                }
                self.playing = false;
                self.gesture = Some(Gesture::Seek);
            } else if x < LEFT {
                if y >= TOP + 38 {
                    let index = ((y - TOP - 38) / 26) as usize + self.scroll;
                    if index < self.scene.rig().bones.len() {
                        self.scene.bone = index;
                    }
                }
                return Ok(());
            } else if x >= r.right - RIGHT {
                let dx = x - (r.right - RIGHT + 128);
                let dy = y - TOP - 70;
                if (0..210).contains(&dy) {
                    self.channel = (dy / 30) as usize;
                }
                if bottom - TOP >= 405 && (350..401).contains(&(y - TOP)) {
                    return self.action(
                        h,
                        if self.scene.rig().slots.is_empty() {
                            IMPORT
                        } else if x < r.right - RIGHT / 2 {
                            PREV_SLOT
                        } else {
                            NEXT_SLOT
                        },
                    );
                }
                if (-54..0).contains(&dx) && (0..210).contains(&dy) && dy % 30 < 23 {
                    return self.action(h, 471);
                }
                if (0..49).contains(&dx) && (0..210).contains(&dy) && dy % 30 < 23 {
                    return self.action(h, COLUMNS + (dy / 30 * 2 + dx / 26) as usize);
                }
                return Ok(());
            } else if y >= graph_top && dock > 0 {
                if y < graph_top + 25 {
                    return self.action(h, CHANNEL);
                }
                self.playing = false;
                let graph = Graph::new(
                    &self.scene,
                    Channel::ALL[self.channel],
                    r.right - LEFT - RIGHT - 24,
                    dock - 42,
                );
                let hit = graph.hit(&self.scene, graph_point);
                self.gesture = Some(Gesture::Graph {
                    graph,
                    hit,
                    start: graph_point,
                    end: graph_point,
                });
            } else if self.painting {
                self.playing = false;
                self.gesture = Some(Gesture::Stroke(Box::new(Stroke::begin(
                    &self.scene,
                    position,
                    self.radius,
                    self.strength,
                    self.brush,
                )?)));
            } else if self.overlay {
                let hit = self.scene.pick(camera, position)?;
                if let Some((i, tip)) = hit {
                    self.playing = false;
                    self.scene.bone = i;
                    self.scroll = i
                        .saturating_sub(((bottom - TOP - 43) / 26).saturating_sub(1) as usize)
                        .max(self.scroll.min(i));
                    self.gesture = Some(Gesture::Bone {
                        start: p,
                        end: p,
                        tip,
                    });
                }
            }
            if self.gesture.is_some() {
                unsafe {
                    SetCapture(h);
                }
            }
        }
        match &mut self.gesture {
            Some(Gesture::Stroke(st)) => st.extend(position),
            Some(Gesture::Graph { end, .. }) => *end = graph_point,
            Some(Gesture::Seek) => {
                let progress = ((x - LEFT) as f64 / (r.right - LEFT - 24) as f64).clamp(0., 1.);
                let step = TICKS_PER_SECOND / 24;
                self.scene.tick = if progress == 1. {
                    self.scene.duration()
                } else {
                    ((progress * self.scene.duration() as f64 / step as f64).round() as i64 * step)
                        .min(self.scene.duration())
                };
            }
            Some(Gesture::Pan(a, b, old)) => {
                self.scene.camera = Some(Camera {
                    center: [
                        old.center[0] - f64::from(x - *a) / old.zoom,
                        old.center[1] + f64::from(y - *b) / old.zoom,
                    ],
                    ..*old
                })
            }
            Some(Gesture::Bone { end, .. }) => *end = p,
            None => return Ok(()),
        }
        if msg == 514 || msg == 520 {
            let drag = self.gesture.take();
            unsafe {
                ReleaseCapture();
            }
            if let Some(Gesture::Stroke(st)) = drag {
                return st.commit(&mut self.scene);
            }
            if let Some(Gesture::Graph {
                graph,
                hit,
                start,
                end,
            }) = drag
            {
                if (end[0] - start[0]).hypot(end[1] - start[1]) <= 2. {
                    if let Hit::Key(_, tick, _) = hit {
                        self.scene.tick = tick;
                        return Ok(());
                    }
                    if matches!(hit, Hit::Control(..)) {
                        return Ok(());
                    }
                }
                return graph.commit(&mut self.scene, hit, end);
            }
            if let Some(Gesture::Bone { start, end, tip }) = drag
                && (end[0] - start[0]).hypot(end[1] - start[1]) * camera.zoom > 2.
            {
                self.scene.drag(start, end, tip)?;
            }
        }
        Ok(())
    }
}

impl Editor {
    fn dock(&self, vh: i32) -> i32 {
        if self.graph {
            (vh / 2).clamp(120, 240)
        } else {
            0
        }
    }
    fn draw_graph(&self, g: &Surface, width: i32, y: i32, height: i32) {
        let s = &self.scene;
        let channel = Channel::ALL[self.channel];
        let graph = Graph::new(s, channel, width - 24, height - 42);
        let (x0, y0) = (LEFT + 12, y + 30);
        let loc = |p: Point| {
            (
                x0 + p[0].clamp(0., graph.width).round() as i32,
                y0 + p[1].clamp(0., graph.height).round() as i32,
            )
        };
        g.rect(LEFT, y, width, height, 0x141f2b);
        g.text(x0,y+3,width-22,&format!("{channel:?}   {:.3}      Tab   Change component      Click   Insert      Drag   Edit",s.value(channel)),MINT);
        for i in 0..=4 {
            let (x, y) = loc([i as f64 * graph.width / 4., i as f64 * graph.height / 4.]);
            g.rect(x0, y, width - 24, 1, 0x324154);
            g.rect(x, y0, 1, height - 42, 0x324154);
        }
        let marker = graph.point([s.tick as f64, 0.])[0];
        g.rect(x0 + marker as i32, y0, 1, height - 42, MINT);
        let Some(t) = graph.track(s) else { return };
        let mut prev = None;
        for x in 0..=(width - 24) {
            let (tick, _) = graph.coords([x as f64, 0.]);
            if let Some(v) = t.sample_component(tick, 0) {
                let p = loc(graph.point([tick as f64, v]));
                if let Some(start) = prev {
                    g.line(start, p, 2, MINT);
                }
                prev = Some(p);
            }
        }
        for k in &t.keys {
            if let Value::Scalar(v) = k.value {
                let (x, y) = loc(graph.point([k.tick as f64, v]));
                g.rect(
                    x - 4,
                    y - 4,
                    9,
                    9,
                    if s.tick == k.tick { LIGHT } else { GOLD },
                );
            }
        }
        for (hit, p) in graph.handles(s) {
            if let Hit::Control(_, start, span, _, first) = hit {
                let anchor = if first {
                    start
                } else {
                    [start[0] + span[0], start[1] + span[1]]
                };
                let (x, y) = loc(graph.point(p));
                g.line(loc(graph.point(anchor)), (x, y), 1, GOLD);
                g.rect(x - 3, y - 3, 7, 7, GOLD);
            }
        }
        if let Some(Gesture::Graph { start, end, .. }) = self.gesture {
            let (x, y) = loc(end);
            let (tick, v) = graph.coords(end);
            g.line(loc(start), (x, y), 1, LIGHT);
            g.rect(x - 4, y - 4, 9, 9, LIGHT);
            g.text(
                x + 9,
                y - 12,
                170,
                &format!("{:.3}s   {v:.3}", tick as f64 / TICKS_PER_SECOND as f64),
                LIGHT,
            );
        }
    }
}
