use super::*;

const GARMIN: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="Garmin" xmlns="http://www.topografix.com/GPX/1/1" xmlns:gpxtpx="http://www.garmin.com/xmlschemas/TrackPointExtension/v1">
  <metadata><name>Tom &amp; Jerry&#33;</name></metadata>
  <trk>
    <name><![CDATA[Morning <run>]]></name>
    <trkseg>
      <trkpt lat="47.36" lon="8.50">
        <ele>400</ele>
        <time>2026-01-01T08:00:00Z</time>
        <extensions><gpxtpx:TrackPointExtension><gpxtpx:hr>120</gpxtpx:hr></gpxtpx:TrackPointExtension></extensions>
      </trkpt>
      <trkpt lat="47.38" lon="8.54"/>
    </trkseg>
  </trk>
</gpx>
"#;

const SEGMENT: Line = Line::Segment(0, 0);

#[test]
fn saving_keeps_what_trackdoor_does_not_edit() {
    let document = Document::parse(GARMIN).unwrap();
    let saved = document.to_xml();
    assert!(saved.contains("<gpxtpx:hr>120</gpxtpx:hr>"));
    assert!(saved.contains("Tom &amp; Jerry!"));
    assert!(saved.contains("<![CDATA[Morning <run>]]>"));
    assert!(saved.contains("xmlns:gpxtpx="));
    assert_eq!(Document::parse(&saved).unwrap().to_xml(), saved);
}

#[test]
fn points_are_moved_inserted_and_removed() {
    let mut document = Document::parse(GARMIN).unwrap();
    document.move_point(SEGMENT, 0, [8.6, 47.4]);
    document.insert_point(SEGMENT, 1, [8.7, 47.5]);
    document.insert_point(SEGMENT, 3, [8.8, 47.6]);
    assert_eq!(
        document.positions(SEGMENT),
        [[8.6, 47.4], [8.7, 47.5], [8.54, 47.38], [8.8, 47.6]]
    );
    assert_eq!(
        document.point_field(SEGMENT, 0, "ele").as_deref(),
        Some("400")
    );
    document.remove_point(SEGMENT, 0);
    assert_eq!(document.positions(SEGMENT).len(), 3);
}

#[test]
fn a_new_document_follows_the_schema_order() {
    let mut document = Document::default();
    let segment = document.add_track();
    document.insert_point(segment, 0, [1.0, 2.0]);
    document.insert_point(Line::Waypoints, 0, [3.0, 4.0]);
    document.set_name(Named::Waypoint(0), "Hut");
    document.set_elevation(Line::Waypoints, 0, Some(12.5));
    let saved = document.to_xml();
    assert!(saved.find("<wpt").unwrap() < saved.find("<trk>").unwrap());
    assert!(saved.find("<ele>").unwrap() < saved.find("<name>").unwrap());
    let read = Document::parse(&saved).unwrap();
    assert_eq!(read.name(Named::Waypoint(0)), "Hut");
    assert_eq!(read.positions(segment), [[1.0, 2.0]]);
}

#[test]
fn removing_the_only_segment_removes_the_track() {
    let mut document = Document::parse(GARMIN).unwrap();
    document.remove_line(SEGMENT);
    assert_eq!(document.track_count(), 0);
}

#[test]
fn prefixed_files_keep_their_prefix() {
    let source = r#"<g:gpx xmlns:g="http://www.topografix.com/GPX/1/1"/>"#;
    let mut document = Document::parse(source).unwrap();
    document.add_track();
    assert!(document.to_xml().contains("<g:trkseg/>"));
}

#[test]
fn broken_files_are_refused() {
    assert!(Document::parse("<kml/>").is_err());
    assert!(Document::parse("<gpx><trk>").is_err());
    assert!(Document::parse(r#"<gpx><wpt lat="91" lon="0"/></gpx>"#).is_err());
}
