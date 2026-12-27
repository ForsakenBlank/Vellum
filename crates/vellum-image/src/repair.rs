//! repairs that ai models draw on a layer of their own: objects removed, faces restored,
//! noise reduced and colour added. the photo itself is never changed, so a repair can be
//! faded, masked or deleted like any other layer.

use serde::{Deserialize, Serialize};
use vellum_ai::Colouriser;
use vellum_gpu::BlendMode;

use crate::ai_select::look_stamp;
use crate::commands::Edit;
use crate::document::{EditTarget, ImageDocument, Layer, LayerId};
use crate::raster::Raster;
use crate::removal::RemoveMark;

/// noise reduction is strong, so a little of the photo's own grain is left in
const NOISE_OPACITY: f32 = 0.8;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Repair {
    /// what the marks cover, or the selection when there are none
    RemoveObject {
        #[serde(default)]
        marks: Vec<RemoveMark>,
    },
    RestoreFaces,
    ReduceNoise,
    /// colour for a black and white photo
    Colourise {
        #[serde(default)]
        which: Colouriser,
    },
}

impl Repair {
    pub fn title(&self) -> &'static str {
        match self {
            Self::RemoveObject { .. } => "Remove object",
            Self::RestoreFaces => "Restore faces",
            Self::ReduceNoise => "Reduce noise",
            Self::Colourise { .. } => "Colourise",
        }
    }

    fn layer_name(&self) -> &'static str {
        match self {
            Self::RemoveObject { .. } => "Removed object",
            Self::RestoreFaces => "Restored faces",
            Self::ReduceNoise => "Reduced noise",
            Self::Colourise { .. } => "Colour",
        }
    }
}

/// what a repair looks at: the layer picked and everything under it, as one picture. what
/// is above, like text, would otherwise end up drawn into the repair.
pub struct Under {
    pub doc: ImageDocument,
    parent: Option<LayerId>,
    index: usize,
}

/// `over` is the layer the repair goes on top of, or the top of the document
pub fn under(doc: &ImageDocument, over: Option<LayerId>) -> Result<Under, String> {
    let mut seen = doc.clone();
    seen.quick_mask = false;
    let Some(id) = over else {
        return Ok(Under {
            index: doc.layers.len(),
            parent: None,
            doc: seen,
        });
    };
    let (parent, mut last) = doc.locate(id).ok_or("That layer is gone.")?;
    // layers clipped to this one belong to it, and one put between would take them over
    let beside = doc.siblings(parent).ok_or("That layer is gone.")?;
    while beside.get(last + 1).is_some_and(|l| l.clipped) {
        last += 1;
    }
    let (mut level, mut keep) = (parent, last);
    loop {
        if let Some(list) = seen.siblings_mut(level) {
            list.truncate(keep + 1);
        }
        let Some(group) = level else { break };
        (level, keep) = doc.locate(group).ok_or("That layer is gone.")?;
    }
    Ok(Under {
        doc: seen,
        parent,
        index: last + 1,
    })
}

/// what a model drew, ready to become a layer
#[derive(Debug, Clone)]
pub struct Drawn {
    pub raster: Raster,
    /// [`look_stamp`] of what it was drawn from
    pub stamp: u64,
}

/// puts a repair on a new layer above the one it was made for
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddRepair {
    #[serde(default)]
    pub id: Option<LayerId>,
    pub repair: Repair,
    /// what the model drew. it runs in a job before the command does.
    #[serde(skip)]
    pub drawn: Option<Drawn>,
}

impl Edit for AddRepair {
    const KIND: &'static str = "image.repair.add";
    const TITLE: &'static str = "Repair with AI";
    const DESCRIPTION: &'static str =
        "Remove an object, restore faces, reduce noise or colourise, on a new layer.";

    fn name(&self) -> String {
        self.repair.title().to_owned()
    }

    fn run(&mut self, doc: &mut ImageDocument) -> Result<(), String> {
        let title = self.repair.title();
        let drawn = self
            .drawn
            .as_ref()
            .ok_or_else(|| format!("{title} needs the AI model, so run it from the Image menu."))?;
        let place = under(doc, self.id)?;
        if look_stamp(&place.doc) != drawn.stamp {
            return Err(format!(
                "The picture changed while the model worked on it. Run {title} again."
            ));
        }
        let id = doc.new_id();
        let name = doc.fresh_name(self.repair.layer_name());
        let mut layer = Layer::pixels(id, name, drawn.raster.clone());
        match self.repair {
            Repair::ReduceNoise => layer.opacity = NOISE_OPACITY,
            // only the colour counts, so the photo's own light and grain stay
            Repair::Colourise { .. } => layer.blend = BlendMode::Color,
            _ => {}
        }
        if !doc.insert(place.parent, place.index, layer) {
            return Err("The group that layer was in is gone.".into());
        }
        doc.active = Some(id);
        doc.target = EditTarget::Pixels;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use vellum_gpu::IRect;

    use super::*;
    use crate::raster::Depth;

    fn filled(id: u32, name: &str, v: f32) -> Layer {
        let mut r = Raster::rgba(Depth::U8);
        r.write(IRect::of_size(4, 4), &[v, v, v, 1.0].repeat(16));
        Layer::pixels(LayerId(id), name, r)
    }

    /// photo, group [inside, clipped, above in group], title
    fn doc() -> ImageDocument {
        let mut d = ImageDocument::empty("test", 4, 4, Depth::U8);
        let mut clipped = filled(3, "clipped", 0.6);
        clipped.clipped = true;
        let inside = vec![filled(2, "inside", 0.4), clipped, filled(4, "above", 0.8)];
        d.layers = vec![
            filled(1, "photo", 0.2),
            Layer::group(LayerId(5), "group", inside),
            filled(6, "title", 1.0),
        ];
        d.next_id = 10;
        d
    }

    fn names(d: &ImageDocument) -> Vec<&str> {
        d.all_layers().iter().map(|l| l.name.as_str()).collect()
    }

    fn add(d: &mut ImageDocument, over: Option<u32>, repair: Repair) -> Result<(), String> {
        let id = over.map(LayerId);
        let stamp = look_stamp(&under(d, id).unwrap().doc);
        let raster = filled(0, "", 0.5).raster().unwrap().clone();
        AddRepair {
            id,
            repair,
            drawn: Some(Drawn { raster, stamp }),
        }
        .run(d)
    }

    #[test]
    fn a_repair_sees_its_layer_and_what_is_under_it() {
        let d = doc();
        let at = |over| under(&d, over).unwrap();
        assert_eq!(names(&at(Some(LayerId(1))).doc), ["photo"]);
        let mut inside = names(&at(Some(LayerId(2))).doc).join(" ");
        assert!(!inside.contains("above") && !inside.contains("title"));
        assert!(inside.contains("photo") && inside.contains("clipped"));
        inside = names(&at(None).doc).join(" ");
        assert!(inside.contains("title"));
        assert!(under(&d, Some(LayerId(99))).is_err());
    }

    #[test]
    fn it_lands_right_above_without_taking_over_clipped_layers() {
        let mut d = doc();
        add(&mut d, Some(2), Repair::RestoreFaces).unwrap();
        let group: Vec<&str> = d.layers[1]
            .children()
            .iter()
            .map(|l| l.name.as_str())
            .collect();
        assert_eq!(group, ["inside", "clipped", "Restored faces 1", "above"]);
        assert_eq!(d.active_layer().unwrap().name, "Restored faces 1");
        // the next one builds on the first
        let active = d.active.map(|l| l.0);
        let marks = Vec::new();
        add(&mut d, active, Repair::RemoveObject { marks }).unwrap();
        assert_eq!(d.layers[1].children()[3].name, "Removed object 1");

        add(&mut d, None, Repair::ReduceNoise).unwrap();
        let top = d.layers.last().unwrap();
        assert_eq!((top.name.as_str(), top.opacity), ("Reduced noise 1", 0.8));
    }

    #[test]
    fn changes_above_do_not_matter_and_changes_under_do() {
        let mut d = doc();
        let stamp = look_stamp(&under(&d, Some(LayerId(1))).unwrap().doc);
        let mut edit = AddRepair {
            id: Some(LayerId(1)),
            repair: Repair::RestoreFaces,
            drawn: Some(Drawn {
                raster: Raster::rgba(Depth::U8),
                stamp,
            }),
        };
        d.layers[2].visible = false;
        edit.run(&mut d).unwrap();
        d.layers[0].opacity = 0.5;
        assert!(edit.run(&mut d).unwrap_err().contains("changed"));
        edit.drawn = None;
        assert!(edit.run(&mut d).unwrap_err().contains("menu"));
    }
}
