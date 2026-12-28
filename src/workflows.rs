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

/// Stages that suit any subject. `docs/PAINTING_GUIDE.md` explains the techniques.
const ANY_SUBJECT: Workflow = Workflow {
    id: "any-subject",
    title: "Any subject",
    summary: "A flexible path from idea to finished painting for landscapes, still life, animals, buildings, abstracts and more. Skip or repeat stages to suit the subject.",
    inputs: &[
        "A subject, plus a reference image if there is one. Inspect the reference yourself and start from a blank canvas.",
        "The painting guide: run the guide command for brushes, mixing, layering and session requests.",
    ],
    checkpoints: &[
        Checkpoint {
            id: "plan",
            title: "Plan",
            steps: &[
                "Choose the canvas shape, the focal point, the light direction and the mood.",
                "Name three to five values from dark to light and say which large shape gets each one.",
                "Choose six to twelve colors and turn them into recipes with the mix command.",
            ],
            tools: &["set_canvas_size, mix"],
            review: &["Can you describe the picture as fewer than seven large shapes?"],
        },
        Checkpoint {
            id: "sketch",
            title: "Sketch",
            steps: &[
                "Place the large shapes, horizon and focal point with light charcoal lines. Skip this for loose abstracts.",
                "Move or redraw anything that sits dead center, touches an edge or lines up by accident.",
            ],
            tools: &["apply with charcoal strokes, clear_sketch, capture"],
            review: &["Do the proportions and spacing hold up at thumbnail size?"],
        },
        Checkpoint {
            id: "block-in",
            title: "Block-in",
            steps: &[
                "Cover the canvas from back to front with large Flat and Filbert strokes. Use average colors and no detail.",
                "Clear the sketch once its shapes are painted.",
            ],
            tools: &["set_mix, auto_flow, apply_batch, clear_sketch"],
            review: &[
                "Does the thumbnail already read as the subject?",
                "Are the darkest and lightest areas where you planned them?",
            ],
        },
        Checkpoint {
            id: "form-and-edges",
            title: "Form and edges",
            steps: &[
                "Divide each large shape into light, middle and shadow. Let strokes follow the form.",
                "Blend turning edges and distant shapes while the paint is wet. Keep overlaps and the focal point crisp.",
            ],
            tools: &["Filbert, wiped Soft Mop along boundaries, capture region"],
            review: &[
                "Does every form turn away from the same light?",
                "Are some edges soft and some sharp?",
            ],
        },
        Checkpoint {
            id: "layers-and-texture",
            title: "Layers and texture",
            steps: &[
                "Dry the canvas. Glaze shadows and color shifts with a low laydown.",
                "Add broken texture with a light Fan or Flat. Suggest repeated things such as leaves in clusters.",
            ],
            tools: &["dry_canvas, stroke transfer, Fan, splatter"],
            review: &["Does the texture describe the surface without covering the block-in?"],
        },
        Checkpoint {
            id: "details",
            title: "Details and accents",
            steps: &[
                "Dry the canvas. Spend most of the small strokes at the focal point.",
                "Add the darkest accents, then the brightest highlights with thick paint. Stop while they are still few.",
            ],
            tools: &["Round, palette_knife, capture region"],
            review: &[
                "Where does your eye land first in the thumbnail? Is it the focal point?",
                "Which marks could you remove without losing anything?",
            ],
        },
        Checkpoint {
            id: "finish",
            title: "Finish",
            steps: &[
                "Compare the thumbnail with the plan and correct the one or two largest differences.",
                "Turn on studio light if relief, gloss or metal matter. Save the project, image and recording.",
            ],
            tools: &["set_lighting, render, save_recording"],
            review: &["Does it match the subject, light and mood you set out to paint?"],
        },
    ],
    outputs: &["Native .pigment project", "PNG", "Replayable recording JSON"],
};

const PROFESSIONAL: Workflow = Workflow {
    id: "professional",
    title: "Professional painting",
    summary:
        "Develop an original painting through research, studies, selective detail and critique.",
    inputs: &["Subject, constraints and optional references"],
    checkpoints: &[
        Checkpoint {
            id: "research",
            title: "Research",
            steps: &["Collect complementary references and credit them."],
            tools: &["Host image search and journal_note"],
            review: &["Which question does each image answer?"],
        },
        Checkpoint {
            id: "observation",
            title: "Observation",
            steps: &["Measure proportions, lighting and negative shapes."],
            tools: &["inspect_view"],
            review: &["What surprised you?"],
        },
        Checkpoint {
            id: "design",
            title: "Design",
            steps: &["Compare three distinct silhouettes."],
            tools: &["study_compare"],
            review: &["Which reads at a glance?"],
        },
        Checkpoint {
            id: "values",
            title: "Values",
            steps: &["Group three to five tones and plan edges."],
            tools: &["capture"],
            review: &["Where is the sharpest contrast?"],
        },
        Checkpoint {
            id: "palette",
            title: "Palette",
            steps: &["Test physical mixtures and color keys for finalists."],
            tools: &["palette_inventory"],
            review: &["Which key unifies the scene?"],
        },
        Checkpoint {
            id: "block-in",
            title: "Block-in",
            steps: &["Tone the ground and connect major masses. For a registered study, review a block page before applying it."],
            tools: &["paint_region", "material_presets", "plan_target", "plan_clip"],
            review: &["Does the composition survive blur?"],
        },
        Checkpoint {
            id: "development",
            title: "Development",
            steps: &["Model planes and cut back negative space."],
            tools: &["gesture"],
            review: &["Does the light agree across forms?"],
        },
        Checkpoint {
            id: "detail",
            title: "Detail",
            steps: &["Resolve selective focal marks."],
            tools: &["plan_marks"],
            review: &["What can remain implied?"],
        },
        Checkpoint {
            id: "critique",
            title: "Critique",
            steps: &["Compare inspection views and earlier checkpoints."],
            tools: &["checkpoint_compare"],
            review: &["Which three weaknesses matter most?"],
        },
        Checkpoint {
            id: "refinement",
            title: "Refinement",
            steps: &["Try subtraction before adding marks. Protect successful passages and inspect a selective detail pass."],
            tools: &["branch_switch", "inspect_difference", "inspect_coverage", "plan_target"],
            review: &["Is the earlier version stronger?"],
        },
        Checkpoint {
            id: "preservation",
            title: "Preservation",
            steps: &["Save the project, PNG, recording and illustrated journal."],
            tools: &["journal_export, render, save_recording"],
            review: &["Can another session resume?"],
        },
    ],
    outputs: &["PNG", "Native project", "Recording", "Journal"],
};
pub const WORKFLOWS: &[Workflow] = &[ANY_SUBJECT, LAYERED, PROFESSIONAL, Workflow {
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

pub const LAYERED: Workflow = Workflow {
    id: "layered-portrait",
    title: "Layered portrait in oils",
    summary: "Develop a portrait in twelve reviewed passes. Studio saves the stages, recording and timelapse. The agent supplies the marks and artistic decisions.",
    inputs: &[
        "Choose a pose, crop, light and palette. Use only references allowed by the artist. For construction from imagination, use landmarks and volumes without importing an image.",
        r#"Launch --serve. On a blank canvas send {"op":"workflow_start","workflow":"layered-portrait","out":"Portrait"}. Use a new folder. Optional set_canvas_size comes first."#,
        r#"Send apply or apply_batch with paint events, then capture to review. Use {"op":"workflow_frame"} between passes for finer playback. Correct with additional strokes."#,
        r#"Send {"op":"workflow_checkpoint","stage":"gesture","notes":"Pose reads clearly"} using each returned stage id in order. After the last stage send {"op":"workflow_finish"} or add "mp4":true for FFmpeg on PATH. Recover in a fresh session with {"op":"workflow_resume","out":"Portrait"}."#,
    ],
    checkpoints: &[
        Checkpoint { id: "gesture", title: "Gesture", steps: &["Place the line of action, crop, axes and negative shapes. Leave room for the gesture."], tools: &["Charcoal or a lightly loaded Round"], review: &["Does the pose read at thumbnail size?"] },
        Checkpoint { id: "skeleton", title: "Landmarks and skeleton", steps: &["Locate skull, jaw, eye line and shoulder angles. For hands trace each digit from its own base to the tip."], tools: &["Charcoal, capture"], review: &["Are the joints plausible in perspective? Check attachments even when the digit count is correct."] },
        Checkpoint { id: "volumes", title: "Anatomical volumes", steps: &["Wrap masses around landmarks. Turn cross contours around cheeks, palm pads or tapered joints."], tools: &["Charcoal, Round"], review: &["Which forms pass in front? Can you follow the hidden portions?"] },
        Checkpoint { id: "contour", title: "Refined contour", steps: &["Resolve overlaps and vary line weight. Save construction before clearing any sketch."], tools: &["clear_sketch if rebuilding, charcoal, capture"], review: &["Check silhouette, foreshortening and likeness before adding paint."] },
        Checkpoint { id: "umber", title: "Ground and umber", steps: &["Choose a ground for the lighting. Dry it explicitly if it must stay fixed. Mass shadows with sienna and a little black."], tools: &["dry_canvas, Flat or Round"], review: &["Do the big shapes survive without outlines?"] },
        Checkpoint { id: "chiaroscuro", title: "Light and shadow", steps: &["Separate direct light, half tones, core shadow and reflected light in monochrome. Reserve extremes."], tools: &["Filbert, capture at max_edge 320"], review: &["Does reflected light stay in the shadow family?"] },
        Checkpoint { id: "flesh", title: "Local color", steps: &["Test sienna, yellow, red and white mixtures on the palette. Neutralize shadows sparingly with ultramarine. Adapt the value range to the sitter."], tools: &["set_mix, inspect_palette, Filbert"], review: &["Do the color masses preserve the value study?"] },
        Checkpoint { id: "wet-blend", title: "Wet blending", steps: &["While wet, feather selected transitions along the form. Wipe the Mop between unrelated hues."], tools: &["soft_mop, service wipe with fraction 0 to clean"], review: &["Are focal edges sharp and turning planes softer?"] },
        Checkpoint { id: "glazes", title: "Transparent glazes", steps: &["Use dry_canvas to lock the modeling. Test a reduced load on a dry swatch. Layer warm and cool films selectively. Lift excess while wet."], tools: &["set_mix, service wipe, inspect_pixel, Soft Mop"], review: &["Compare before and after. Does the underlying modeling show through?"] },
        Checkpoint { id: "scumble", title: "Scumbling", steps: &["Dry the glaze where needed. Skim lightly loaded opaque lights across raised planes with broken strokes."], tools: &["Filbert or Fan, dry_canvas"], review: &["Does the texture describe form without overwhelming the halftones?"] },
        Checkpoint { id: "details", title: "Features and corrections", steps: &["Refine eyes, lips or nails and folds. Break up repeated lines and soften overly sharp creases."], tools: &["Round, Soft Mop, capture region"], review: &["Check both the focal crop and whole portrait for anatomy and likeness."] },
        Checkpoint { id: "finish", title: "Final accents", steps: &["Place a few thicker highlights and lose secondary edges into the ground. Review before saving."], tools: &["palette_knife, Round, capture"], review: &["Does the strongest contrast support the intended focal point?"] },
    ],
    outputs: &["Each stage: painting.pigment, preview.png, recording.json and stage.json", "Final: recording.json, manifest.json, timelapse.gif and optional timelapse.mp4"],
};
