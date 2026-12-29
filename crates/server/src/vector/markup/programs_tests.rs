//! Whole files as drawing programs write them, with their notes, clips and defaults. Each is the same
//! drawing as a plain file. Written for these tests, not exported.
use super::tests::icon;
use super::{read, UNSUPPORTED};

const FIGMA: &str = r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
<g clip-path="url(#clip0_102_44)">
<path d="M12 2L22 20H2L12 2Z" fill="#17324D"/>
<path d="M1 23H23" stroke="#17324D" stroke-width="2" stroke-linecap="round"/>
<path fill-rule="evenodd" clip-rule="evenodd" d="M4 4H8V8H4V4ZM5 5V7H7V5H5Z" fill="black" fill-opacity="0.87"/>
</g>
<defs>
<clipPath id="clip0_102_44">
<rect width="24" height="24" fill="white" transform="translate(0 0.000976562)"/>
</clipPath>
</defs>
</svg>
"##;

const FIGMA_SVGO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" fill="none" viewBox="0 0 24 24"><g clip-path="url(#a)"><path fill="#17324D" d="M12 2L22 20H2L12 2Z"/><path stroke="#17324D" stroke-linecap="round" stroke-width="2" d="M1 23H23"/><path fill="#000" fill-opacity=".87" fill-rule="evenodd" d="M4 4H8V8H4V4ZM5 5V7H7V5H5Z" clip-rule="evenodd"/></g><defs><clipPath id="a"><path fill="#fff" d="M0 0h24v24H0z"/></clipPath></defs></svg>"##;

const INKSCAPE: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<!-- Created with Inkscape (http://www.inkscape.org/) -->

<svg
   width="24mm"
   height="24mm"
   viewBox="0 0 24 24"
   version="1.1"
   id="svg5"
   inkscape:version="1.2.2"
   sodipodi:docname="icon.svg"
   xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"
   xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd"
   xmlns="http://www.w3.org/2000/svg"
   xmlns:svg="http://www.w3.org/2000/svg"
   xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
   xmlns:cc="http://creativecommons.org/ns#"
   xmlns:dc="http://purl.org/dc/elements/1.1/">
  <title
     id="title3">Icon</title>
  <sodipodi:namedview
     id="namedview7"
     pagecolor="#ffffff"
     bordercolor="#666666"
     borderopacity="1.0"
     inkscape:pageshadow="2"
     inkscape:pageopacity="0.0"
     inkscape:pagecheckerboard="0"
     inkscape:document-units="mm"
     showgrid="true"
     inkscape:zoom="8"
     inkscape:window-width="1920"
     inkscape:window-maximized="1"
     inkscape:current-layer="layer1">
    <inkscape:grid
       type="xygrid"
       id="grid9" />
    <sodipodi:guide position="0,24" orientation="0,1" id="guide2" />
  </sodipodi:namedview>
  <defs
     id="defs2">
    <inkscape:perspective
       sodipodi:type="inkscape:persp3d"
       inkscape:vp_x="0 : 12 : 1"
       inkscape:vp_z="24 : 12 : 1"
       id="perspective11" />
    <clipPath
       clipPathUnits="userSpaceOnUse"
       id="clipPath12">
      <path
         d="M 0,0 H 24 V 24 H 0 Z"
         id="path14"
         inkscape:connector-curvature="0" />
    </clipPath>
  </defs>
  <metadata
     id="metadata5">
    <rdf:RDF>
      <cc:Work
         rdf:about="">
        <dc:format>image/svg+xml</dc:format>
        <dc:type
           rdf:resource="http://purl.org/dc/dcmitype/StillImage" />
        <dc:title>Icon</dc:title>
      </cc:Work>
    </rdf:RDF>
  </metadata>
  <g
     inkscape:label="Layer 1"
     inkscape:groupmode="layer"
     id="layer1"
     clip-path="url(#clipPath12)"
     style="display:inline">
    <path
       style="color:#000000;font-style:normal;font-variant:normal;font-weight:normal;font-stretch:normal;font-size:medium;line-height:normal;font-family:sans-serif;-inkscape-font-specification:'sans-serif, Normal';font-variant-ligatures:normal;font-feature-settings:normal;text-indent:0;text-align:start;text-decoration:none;text-decoration-color:#000000;letter-spacing:normal;writing-mode:lr-tb;direction:ltr;baseline-shift:baseline;text-anchor:start;white-space:normal;clip-rule:nonzero;display:inline;overflow:visible;visibility:visible;opacity:1;isolation:auto;mix-blend-mode:normal;color-interpolation:sRGB;color-interpolation-filters:linearRGB;solid-color:#000000;solid-opacity:1;vector-effect:none;fill:#17324d;fill-opacity:1;fill-rule:nonzero;stroke:none;stroke-width:0.264583px;stroke-linecap:butt;stroke-linejoin:miter;stroke-miterlimit:4;stroke-dasharray:none;stroke-dashoffset:0;stroke-opacity:1;marker:none;paint-order:markers fill stroke;color-rendering:auto;shape-rendering:auto;enable-background:accumulate;stop-color:#000000"
       d="M12 2L22 20H2L12 2Z"
       id="path846"
       sodipodi:nodetypes="cccc"
       inkscape:connector-curvature="0" />
    <path
       style="fill:none;stroke:#17324d;stroke-width:2;stroke-linecap:round;stroke-linejoin:miter;stroke-dasharray:none;stroke-opacity:1"
       d="M1 23H23"
       id="path900"><inkscape:note /></path>
    <path
       style="opacity:1;fill:#000000;fill-opacity:0.87;fill-rule:evenodd"
       d="M4 4H8V8H4V4ZM5 5V7H7V5H5Z"
       id="rect902" />
  </g>
</svg>
"##;

const ILLUSTRATOR: &str = r##"<?xml version="1.0" encoding="utf-8"?>
<!-- Generator: Adobe Illustrator 16.0.0, SVG Export Plug-In . SVG Version: 6.00 Build 0)  -->
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
<svg version="1.1" id="Layer_1" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" x="0px" y="0px"
	 width="24px" height="24px" viewBox="0 0 24 24" enable-background="new 0 0 24 24" xml:space="preserve">
<g id="Layer_2" display="none">
	<image display="inline" overflow="visible" width="24" height="24" xlink:href="template.png"></image>
</g>
<g>
	<path fill="#17324D" d="M12 2L22 20H2L12 2Z"/>
	<path fill="none" stroke="#17324D" stroke-width="2" stroke-linecap="round" stroke-miterlimit="10" d="M1 23H23"/>
	<path opacity="0.87" fill-rule="evenodd" clip-rule="evenodd" d="M4 4H8V8H4V4ZM5 5V7H7V5H5Z"/>
</g>
</svg>
"##;

const SKETCH: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<svg width="24px" height="24px" viewBox="0 0 24 24" version="1.1" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:sketch="http://www.bohemiancoding.com/sketch/ns">
    <!-- Generator: Sketch 3.2 - http://www.bohemiancoding.com/sketch -->
    <title>icon</title>
    <desc>Created with Sketch.</desc>
    <defs></defs>
    <g id="Page-1" stroke="none" stroke-width="1" fill="none" fill-rule="evenodd" sketch:type="MSPage">
        <sketch:guides/>
        <g id="icon" sketch:type="MSArtboardGroup">
            <path d="M12 2L22 20H2L12 2Z" id="Triangle" fill="#17324D" fill-rule="nonzero" sketch:type="MSShapeGroup"></path>
            <path d="M1 23H23" id="Line" stroke="#17324D" stroke-width="2" stroke-linecap="round"></path>
            <path d="M4 4H8V8H4V4ZM5 5V7H7V5H5Z" id="Frame" fill="#000000" fill-opacity="0.87"></path>
        </g>
    </g>
</svg>
"##;

const AFFINITY: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
<svg width="100%" height="100%" viewBox="0 0 24 24" version="1.1" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" xml:space="preserve" xmlns:serif="http://www.serif.com/" style="fill-rule:evenodd;clip-rule:evenodd;stroke-linecap:round;stroke-miterlimit:2;">
    <rect id="Artboard1" serif:id="Artboard 1" x="0" y="0" width="24" height="24" style="fill:none;"/>
    <clipPath id="_clip1">
        <rect x="0" y="0" width="24" height="24"/>
    </clipPath>
    <g clip-path="url(#_clip1)">
        <path d="M12 2L22 20H2L12 2Z" style="fill:rgb(23,50,77);fill-rule:nonzero;"/>
        <path d="M1 23H23" style="fill:none;stroke:rgb(23,50,77);stroke-width:2px;"/>
        <path d="M4 4H8V8H4V4ZM5 5V7H7V5H5Z" style="fill-opacity:0.87;"/>
    </g>
</svg>
"##;

#[test]
fn files_of_drawing_programs_are_read_like_plain_ones() {
    let plain = r##"<path d="M12 2L22 20H2L12 2Z" fill="#17324D"/>
        <path d="M1 23H23" fill="none" stroke="#17324D" stroke-width="2" stroke-linecap="round"/>
        <path d="M4 4H8V8H4V4ZM5 5V7H7V5H5Z" fill="#000000" fill-opacity=".87" fill-rule="evenodd"/>"##;
    let plain = read(&icon(plain)).unwrap();
    assert_eq!(plain.shapes.len(), 3);
    for (program, markup, size) in [
        ("Figma", FIGMA, Some([24.0; 2])),
        ("Figma and SVGO", FIGMA_SVGO, Some([24.0; 2])),
        // Millimeters and percents are no pixels: these come in at the size of their view box.
        ("Inkscape", INKSCAPE, None),
        ("Illustrator", ILLUSTRATOR, Some([24.0; 2])),
        ("Sketch", SKETCH, Some([24.0; 2])),
        ("Affinity", AFFINITY, None),
    ] {
        let mut drawing = read(markup).unwrap_or_else(|error| panic!("{program}: {error}"));
        assert_eq!(drawing.size, size, "{program}");
        drawing.size = None;
        for (shape, plain) in drawing.shapes.iter_mut().zip(&plain.shapes) {
            // One shape with one paint: its opacity and that of the paint are the same.
            if let (Some(fill), Some(own)) = (&mut shape.fill, &plain.fill) {
                fill.opacity *= shape.opacity;
                shape.opacity = 1.0;
                // What no fill is given is black, whatever says so.
                if fill.color == crate::vector::Color::Current {
                    fill.color = own.color.clone();
                }
            }
        }
        assert_eq!(drawing, plain, "{program}");
    }
}

/// What these programs also write and a vector does not take, so that a change of it is noticed.
#[test]
fn some_of_what_these_programs_write_is_still_refused() {
    let elsewhere = "it takes url(#…) with the id of a <clipPath> in the file";
    for (markup, message) in [
        // Figma: a mask instead of a clip, also around Google's symbols.
        (
            FIGMA.replace(
                "clip-path=\"url(#clip0_102_44)\"",
                "mask=\"url(#mask0_1_2)\"",
            ),
            format!("mask on <g> on line 2 {UNSUPPORTED}"),
        ),
        // Illustrator: classes, the clip as a <use>, and declarations of its own.
        (
            ILLUSTRATOR.replace(
                "<g>\n",
                "<style type=\"text/css\">\n.st0{fill:#17324D;}\n</style>\n<g>\n",
            ),
            format!("<style> on line 9 {UNSUPPORTED}"),
        ),
        (
            ILLUSTRATOR.replace(
                "<g>\n",
                "<defs><rect id=\"SVGID_1_\" width=\"24\" height=\"24\"/></defs>\n<g>\n",
            ),
            format!("<rect> on line 9 in <defs> {UNSUPPORTED}"),
        ),
        (
            ILLUSTRATOR.replace(
                "svg11.dtd\">",
                "svg11.dtd\" [\n\t<!ENTITY ns_svg \"http://www.w3.org/2000/svg\">\n]>",
            ),
            "<!DOCTYPE> on line 3 is not supported: a vector takes one <!DOCTYPE svg> before the \
             <svg>, without declarations of its own; remove it"
                .to_owned(),
        ),
        // Inkscape: a gradient that nothing uses, and a clip that was deleted.
        (
            INKSCAPE.replace(
                "<inkscape:perspective",
                "<linearGradient id=\"a\" /><inkscape:perspective",
            ),
            format!("<linearGradient> on line 42 {UNSUPPORTED}"),
        ),
        (
            INKSCAPE.replace("id=\"clipPath12\"", "id=\"clipPath13\""),
            format!(
                "clip-path=\"url(#clipPath12)\" on <g> on line 68 is not supported: {elsewhere}"
            ),
        ),
    ] {
        assert_eq!(read(&markup), Err(message));
    }
}
