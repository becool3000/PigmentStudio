use serde::Serialize;

#[derive(Serialize)]
pub struct Workflow {
    pub id: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
    pub inputs: &'static [&'static str],
    pub checkpoints: &'static [Checkpoint],
    pub outputs: &'static [&'static str],
}

#[derive(Serialize)]
pub struct Checkpoint {
    pub id: &'static str,
    pub title: &'static str,
    pub steps: &'static [&'static str],
    pub tools: &'static [&'static str],
    pub review: &'static [&'static str],
}

pub const WORKFLOWS: &[Workflow] = &[Workflow {
    id: "portrait",
    title: "Traditional portrait painting",
    summary: "Build the likeness in monochrome, establish color and form, then refine the details. Adapt brushwork, palette, and finish to the reference.",
    inputs: &[
        "A reference photo the agent can inspect. Use it as visual guidance and start Studio from a blank canvas.",
        "Choose a crop and canvas proportions that suit the pose. No repository or existing painting is required.",
    ],
    checkpoints: &[
        Checkpoint {
            id: "construction-and-values",
            title: "Construction and values",
            steps: &[
                "Study the reference for head tilt, silhouette, centerline, feature spacing, and the direction of the main light.",
                "Use light Round strokes to place the skull, jaw, centerline, brow, base of the nose, and mouth. Check their relative positions before refining.",
                "Mix a limited monochrome value family in Studio. Burnt Sienna and Titanium White are one starting point. Use a little Bone Black if you need a deeper value.",
                "Block in the shadow as a connected mass with a Flat or Filbert, then place the light family and a few halftones. Reserve the darkest darks and brightest lights for places that describe form.",
                "Export an underpainting PNG before adding color. View it beside the reference at thumbnail size and correct the large shapes first.",
            ],
            tools: &[
                "Use set_mix for pigment recipes and stroke for pressure-shaped marks. Group related strokes so you can locate them later.",
                "With --serve, use capture with max_edge for a thumbnail or omit it for a full-sized PNG. Use inspect_pixel for a numerical spot check or edit_stroke to adjust a recorded mark.",
            ],
            review: &[
                "Does the silhouette and feature spacing read as this person at thumbnail size?",
                "Are the light and shadow families distinct, and do they match the direction of the light?",
            ],
        },
        Checkpoint {
            id: "color-and-form",
            title: "Color and form",
            steps: &[
                "Mix light, halftone, and shadow swatches using physical pigments. Compare them under the same Studio lighting before using them on the portrait.",
                "Block in the major planes of the forehead, cheeks, nose, and jaw. Adjust temperature within each value family as the reference warrants.",
                "Use a clean Soft Mop or lightly loaded Filbert on selected wet transitions. Follow a contour with the directional Mop where a narrower blend helps preserve an edge.",
            ],
            tools: &[
                "Use palette strokes or set_mix to establish recipes. Capture the palette or use inspect_palette to check a mixture's visible color and wet pigment masses.",
                "Use stroke.transfer to tune pickup and laydown when you want to soften a seam or carry a color through it.",
            ],
            review: &[
                "Does the head still read as solid at thumbnail size?",
                "Does the color support the value structure, and are the firmer edges still in the right places?",
            ],
        },
        Checkpoint {
            id: "details-and-correction",
            title: "Details and correction",
            steps: &[
                "Use a small Round or Filbert for selected features and highlights. Keep their contrast in proportion to the larger values.",
                "Compare a full-canvas thumbnail with the reference. Capture a native-size region to check one feature or transition at a time.",
                "Revise the marks that affect likeness most, then save the native project and the replayable record of the painting.",
            ],
            tools: &[
                "Use strokes_at and edit_stroke to locate and adjust a recorded mark, or apply a new group of corrective strokes.",
                "Use render with a .pigment output path to save the native project, and save_recording for the stroke JSON.",
            ],
            review: &[
                "Which differences in proportion, value, or edge still affect the likeness?",
                "Do the final accents draw attention to the intended focal point?",
            ],
        },
    ],
    outputs: &["Underpainting PNG", "Native .pigment project", "Replayable recording JSON"],
}];

impl Workflow {
    pub fn print(&self) {
        println!("{} ({})\n\n{}", self.title, self.id, self.summary);
        print_list("Inputs", self.inputs);
        for (index, checkpoint) in self.checkpoints.iter().enumerate() {
            println!("\n{}. {}", index + 1, checkpoint.title);
            print_list("Steps", checkpoint.steps);
            print_list("Studio tools", checkpoint.tools);
            print_list("Review", checkpoint.review);
        }
        print_list("Outputs", self.outputs);
    }
}

fn print_list(heading: &str, items: &[&str]) {
    println!("\n{heading}");
    for item in items {
        println!("  - {item}");
    }
}
