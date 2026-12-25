//! In-betweens in the window: their settings, and painting them a little in every redraw.

use crate::{
    document::SaveStamp,
    in_betweens::{self, Ease, Painter, Request, MOST},
    live_agent::PlateReply,
    plates::PlateRequest,
    Studio,
};
use serde_json::Value;

#[derive(Default)]
pub struct BetweenPanel {
    open: bool,
    choice: Choice,
    /// The in-betweens added last, while the painting is as it was right after that.
    made: Option<Made>,
    job: Option<Job>,
}

struct Choice {
    /// Between the drawing before and this one, or else this one and the next.
    before: bool,
    count: u32,
    ease: Ease,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            before: true,
            count: 3,
            ease: Ease::Both,
        }
    }
}

#[derive(Clone)]
struct Made {
    from: String,
    to: String,
    drawings: Vec<String>,
    /// The drawing that was on the easel.
    here: String,
    painting: SaveStamp,
}

struct Job {
    painter: Painter,
    /// Both poses, for a request from the window.
    poses: Option<[String; 2]>,
    agent: Option<PlateReply>,
}

impl BetweenPanel {
    pub(super) fn is_busy(&self) -> bool {
        self.job.is_some()
    }
}

impl Studio {
    pub(super) fn in_betweens_button(&mut self, ui: &mut egui::Ui) {
        let several = self.plates.position().1 > 1;
        let button = egui::Button::new("In-betweens").selected(self.film.between.open);
        if ui
            .add_enabled(several, button)
            .on_hover_text("Let Studio paint the drawings between two poses")
            .on_disabled_hover_text("Copy this frame and change the copy first")
            .clicked()
        {
            let panel = &mut self.film.between;
            panel.open = !panel.open;
            panel.choice.before = self.plates.position().0 > 1;
        }
    }

    /// The poses before and after the new drawings.
    fn chosen_poses(&self) -> Option<[String; 2]> {
        let strip = self.plates.strips().find(|strip| strip.active)?;
        let id = |place: usize| strip.drawings.get(place).map(|(id, _)| (*id).to_owned());
        let (position, count) = self.plates.position();
        Some(if self.film.between.choice.before {
            [id(position.checked_sub(2)?)?, id(position - 1)?]
        } else {
            [id(position - 1)?, id(position % count)?]
        })
    }

    pub(crate) fn in_betweens_ui(&mut self, ctx: &egui::Context) {
        let (position, count) = self.plates.position();
        if !self.film.between.open {
            return;
        }
        if !self.plates.on_glass() || count < 2 {
            self.film.between.open = false;
            return;
        }
        let stamp = self.document.stamp(self.document_appearance());
        let here = self.plates.drawing_id().to_owned();
        let can_change = self.can_change_frames();
        let panel = &mut self.film.between;
        if !panel.is_busy() {
            panel.made =
                (panel.made.take()).filter(|made| made.painting == stamp && made.here == here);
        }
        let made = panel.made.is_some();
        let mut open = true;
        let (mut add, mut remove) = (false, false);
        egui::Window::new("In-betweens")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                let choice = &mut panel.choice;
                ui.add_enabled_ui(can_change, |ui| {
                    ui.add_enabled_ui(!made, |ui| {
                        ui.horizontal(|ui| {
                            choice.before &= position > 1;
                            ui.add_enabled_ui(position > 1, |ui| {
                                ui.selectable_value(&mut choice.before, true, "Before this frame");
                            });
                            let after = if position < count {
                                "After this frame"
                            } else {
                                "After it, back to the first"
                            };
                            ui.selectable_value(&mut choice.before, false, after);
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label("Add");
                        let field = egui::DragValue::new(&mut choice.count).range(1..=MOST);
                        ui.add(field.speed(0.05).suffix(" drawings"));
                    });
                    ui.horizontal(|ui| {
                        for (ease, name, help) in [
                            (Ease::Both, "Soft", "Starts and ends slowly"),
                            (Ease::SpeedUp, "Speeds up", "Starts slowly, like a fall"),
                            (Ease::SlowDown, "Slows down", "Ends slowly, like a landing"),
                            (Ease::Even, "Even", "The same speed all the way"),
                        ] {
                            ui.selectable_value(&mut choice.ease, ease, name)
                                .on_hover_text(help);
                        }
                    });
                    ui.horizontal(|ui| {
                        let name = if made { "Paint again" } else { "Paint" };
                        add = ui.button(name).clicked();
                        remove = made && ui.button("Remove").clicked();
                    });
                });
            });
        panel.open = open;
        if !add && !remove {
            return;
        }
        self.end_stroke();
        self.stop_film();
        let made = self.film.between.made.take();
        let poses = match &made {
            Some(made) => Some([made.from.clone(), made.to.clone()]),
            None => self.chosen_poses(),
        };
        if let Some(made) = made {
            in_betweens::remove(&made.drawings, self);
            self.show_plates();
        }
        if let Some([from, to]) = poses.filter(|_| add) {
            let choice = &self.film.between.choice;
            let request = Request {
                from: Some(from),
                to: Some(to),
                count: choice.count,
                ease: choice.ease,
                hold: None,
            };
            self.plate_request = Some((PlateRequest::AddInBetweens(request), None));
        }
        self.window.request_redraw();
    }

    /// The canvas has to be at rest.
    pub(crate) fn start_in_betweens(&mut self, request: &Request, agent: Option<PlateReply>) {
        self.stop_film();
        match self.plates.plan_in_betweens(request, &self.recording) {
            Ok(plan) => {
                let poses = request.from.clone().zip(request.to.clone());
                let frame = self.plates.frame() + 1;
                let (drawing, plate) = (self.plates.drawing_id(), self.plates.active_id());
                self.film.between.job = Some(Job {
                    painter: Painter::new(plan, drawing, frame, plate),
                    poses: poses
                        .map(|(from, to)| [from, to])
                        .filter(|_| agent.is_none()),
                    agent,
                });
            }
            Err(message) => self.in_betweens_are_done(Err(message), None, agent),
        }
        self.window.request_redraw();
    }

    /// Paints a little more. Call before a frame starts.
    pub(crate) fn step_in_betweens(&mut self) {
        if !self.commands.is_empty() || !self.replay_queue.is_empty() {
            return;
        }
        let Some(mut job) = self.film.between.job.take() else {
            return;
        };
        self.window.request_redraw();
        let Some(result) = job.painter.step(self) else {
            self.show_plates();
            let (made, all) = job.painter.progress();
            self.workbench_status = format!("Painting in-between {} of {all}", (made + 1).min(all));
            self.film.between.job = Some(job);
            return;
        };
        self.show_plates();
        let result = result.map(|unmatched| (job.painter.made, unmatched));
        self.in_betweens_are_done(result, job.poses, job.agent);
    }

    fn in_betweens_are_done(
        &mut self,
        result: Result<(Vec<String>, usize), String>,
        poses: Option<[String; 2]>,
        agent: Option<PlateReply>,
    ) {
        if let Some(agent) = agent {
            let result = result.and_then(|(made, unmatched)| {
                let mut reply = in_betweens::Studio::run(self, PlateRequest::List)?;
                reply["in_betweens"] = made.into();
                reply["strokes_in_one_pose_only"] = Value::from(unmatched);
                self.agent_status = "Agent added in-betweens.".into();
                Ok(reply)
            });
            self.workbench_status.clear();
            let _ = agent.send(result);
            return;
        }
        match result {
            Ok((drawings, unmatched)) => {
                let count = drawings.len();
                self.workbench_status = match unmatched {
                    0 => format!("Added {count} in-betweens. Press Play to see them."),
                    _ => format!(
                        "Added {count} in-betweens. {unmatched} strokes are in one pose only and \
                         switch halfway."
                    ),
                };
                self.film.between.made = poses.map(|[from, to]| Made {
                    from,
                    to,
                    drawings,
                    here: self.plates.drawing_id().to_owned(),
                    painting: self.document.stamp(self.document_appearance()),
                });
            }
            Err(message) => self.workbench_status = message,
        }
    }
}
