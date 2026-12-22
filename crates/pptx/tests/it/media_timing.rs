//! Playback settings of audio and video live in the slide's timing tree (`p:video` / `p:audio`,
//! `p:cMediaNode`), not on the picture.

use std::io::{Cursor, Read, Write};
use std::sync::Arc;

use deckcraft_geom::Xfrm;
use deckcraft_model::{MediaClip, Presentation, Shape, ShapeId, ShapeKind, defaults};

/// A slide with a video in a group and an audio clip, written by us, with `nodes` added to its timing.
/// `{video}` and `{audio}` in `nodes` become the two shapes' ids in the file.
fn import_with(nodes: &str) -> Presentation {
    let mut p = defaults::new_presentation(None);
    let media = p.add_media("tone.mp3", "audio/mpeg", vec![1, 2, 3]).expect("media");
    let shapes: Vec<Shape> = [("TheVideo", true), ("TheAudio", false)]
        .into_iter()
        .map(|(name, video)| Shape {
            id: ShapeId(p.alloc_id().expect("id")),
            name: name.into(),
            xfrm: Some(Xfrm::new(40.0, 40.0, 200.0, 100.0)),
            kind: ShapeKind::Media(MediaClip { media, video, volume: 1.0, ..Default::default() }),
            ..Default::default()
        })
        .collect();
    let mut shapes = shapes.into_iter();
    let video = shapes.next().expect("video");
    let group = Shape {
        id: ShapeId(p.alloc_id().expect("id")),
        name: "Group".into(),
        xfrm: video.xfrm,
        kind: ShapeKind::Group { child: Xfrm::new(40.0, 40.0, 200.0, 100.0), children: vec![video] },
        ..Default::default()
    };
    let slide = Arc::make_mut(&mut p.slides[0]);
    slide.shapes = std::iter::once(group).chain(shapes).collect();
    let bytes = deckcraft_pptx::export(&p).expect("export");

    let mut zin = zip::ZipArchive::new(Cursor::new(bytes)).expect("zip");
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..zin.len() {
        let mut f = zin.by_index(i).expect("entry");
        let name = f.name().to_string();
        let mut data = Vec::new();
        f.read_to_end(&mut data).expect("read");
        if name == "ppt/slides/slide1.xml" {
            let xml = String::from_utf8(data).expect("utf8");
            let spid = |name: &str| {
                let before = &xml[..xml.find(&format!("name=\"{name}\"")).expect("shape")];
                let start = before.rfind("id=\"").expect("id") + 4;
                before[start..start + before[start..].find('"').expect("quote")].to_string()
            };
            let nodes = nodes.replace("{video}", &spid("TheVideo")).replace("{audio}", &spid("TheAudio"));
            let timing = format!(
                r#"<p:timing><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst>{nodes}</p:childTnLst></p:cTn></p:par></p:tnLst></p:timing></p:sld>"#
            );
            data = xml.replace("</p:sld>", &timing).into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default()).expect("start");
        out.write_all(&data).expect("write");
    }
    deckcraft_pptx::import(&out.finish().expect("finish").into_inner()).expect("import")
}

fn clip(shapes: &[Shape], video: bool) -> Option<&MediaClip> {
    shapes.iter().find_map(|s| match &s.kind {
        ShapeKind::Media(m) if m.video == video => Some(m),
        ShapeKind::Group { children, .. } => clip(children, video),
        _ => None,
    })
}

fn node(tag: &str, outer: &str, attrs: &str, ctn: &str, shape: &str) -> String {
    format!(
        r#"<p:{tag}{outer}><p:cMediaNode{attrs}><p:cTn id="9" display="0"{ctn}/><p:tgtEl><p:spTgt spid="{shape}"/></p:tgtEl></p:cMediaNode></p:{tag}>"#
    )
}

#[test]
fn playback_settings_are_read() {
    let video = node("video", r#" fullScrn="1""#, r#" vol="30000""#, r#" repeatCount="indefinite" fill="remove""#, "{video}");
    let audio = node("audio", "", r#" vol="80000" numSld="999" showWhenStopped="0""#, r#" fill="hold""#, "{audio}");
    let p = import_with(&(video + &audio));
    let v = clip(&p.slides[0].shapes, true).expect("video");
    assert_eq!((v.volume, v.loop_play, v.rewind, v.full_screen), (0.3, true, true, true));
    assert_eq!((v.play_across_slides, v.hide_while_not_playing), (false, false));
    let a = clip(&p.slides[0].shapes, false).expect("audio");
    assert_eq!((a.volume, a.play_across_slides, a.hide_while_not_playing), (0.8, true, true));
    assert_eq!((a.loop_play, a.rewind, a.full_screen), (false, false, false));
}

#[test]
fn omitted_volume_is_half_and_muted_is_silent() {
    let video = node("video", "", "", "", "{video}");
    let audio = node("audio", "", r#" vol="80000" mute="1""#, "", "{audio}");
    let p = import_with(&(video + &audio));
    assert_eq!(clip(&p.slides[0].shapes, true).expect("video").volume, 0.5);
    assert_eq!(clip(&p.slides[0].shapes, false).expect("audio").volume, 0.0);
}

#[test]
fn media_without_a_timing_node_keeps_full_volume() {
    let p = import_with(&node("video", "", "", "", "999999"));
    assert_eq!(clip(&p.slides[0].shapes, true).expect("video").volume, 1.0);
}
