//! What the parts of a Word file are made of, for [`kition_office_core::merge`]: a part that changed
//! keeps what nobody changed in it. The orders are those of the schema (ECMA-376 part 1).

use std::sync::LazyLock;

use kition_office_core::merge::Grammar;

/// The parts of WordprocessingML that are merged, by the last word of their content type.
const PARTS: &[&str] = &[
    "main+xml",
    "header+xml",
    "footer+xml",
    "footnotes+xml",
    "endnotes+xml",
    "comments+xml",
    "styles+xml",
    "numbering+xml",
    "settings+xml",
    "fontTable+xml",
];

/// The grammar of a part of the content type `content_type`; `None` where it is taken as a whole.
pub(crate) fn of(content_type: &str) -> Option<&'static Grammar> {
    let word = content_type.contains("wordprocessingml") || content_type.starts_with("application/vnd.ms-word");
    let known = content_type.rsplit('.').next().is_some_and(|kind| PARTS.contains(&kind));
    (word && known).then_some(&*GRAMMAR)
}

/// The settings in the order of the schema.
fn settings_order() -> &'static str {
    static ORDER: LazyLock<String> = LazyLock::new(|| {
        let name = |local: &&str| {
            format!(
                "{}:{local} ",
                if *local == "mathPr" {
                    "m"
                } else if *local == "schemaLibrary" {
                    "sl"
                } else {
                    "w"
                }
            )
        };
        crate::settings::ORDER.iter().map(name).collect()
    });
    ORDER.as_str()
}

static GRAMMAR: LazyLock<Grammar> = LazyLock::new(|| {
    let ranges = "w:bookmarkStart w:bookmarkEnd w:moveFromRangeStart w:moveFromRangeEnd w:moveToRangeStart w:moveToRangeEnd \
        w:customXmlInsRangeStart w:customXmlInsRangeEnd w:customXmlDelRangeStart w:customXmlDelRangeEnd";
    Grammar::drawing()
        .lists("w:document w:body w:p w:r w:hyperlink w:ins w:del w:moveFrom w:moveTo w:smartTag w:sdt w:sdtContent w:tbl w:tr w:tc w:hdr w:ftr")
        .lists("w:footnote w:endnote w:comment w:fldSimple w:customXml")
        .props("w:footnotes w:endnotes w:comments")
        .props("w:pPr w:rPr w:tblPr w:tblPrEx w:trPr w:tcPr w:sectPr w:sdtPr w:styles w:docDefaults w:rPrDefault w:pPrDefault w:style w:tblStylePr")
        .props("w:numbering w:abstractNum w:num w:lvl w:lvlOverride w:settings w:compat w:footnotePr w:endnotePr w:fonts w:font")
        .props("w:drawing wp:inline wp:anchor pic:pic pic:nvPicPr pic:blipFill a:blip pic:spPr")
        .props("w:tblBorders w:tcBorders w:pBdr w:pgBorders w:tblCellMar w:tcMar w:numPr w:pgNumType")
        // One around a cell is read through.
        .around("w:sdt w:sdtContent w:customXml", "w:tc")
        .joins("w:tc", "w:hMerge", "w:val", "restart")
        .counted("w:tc", "w:gridSpan", "w:val")
        .summed("w:tc", "w:tcW", "w:w")
        // What a control says of its words goes with them. A check box says no more than whether it is
        // checked.
        .spent("w:showingPlcHdr w:dataBinding w15:dataBinding w14:checkbox")
        .spent_by("w:date", "w:fullDate")
        .spent_by("w:dropDownList w:comboBox", "w:lastValue")
        .together("w:hyperlink", "r:id w:anchor w:docLocation")
        .text("w:t w:delText w:instrText w:delInstrText")
        .objects("w:drawing w:pict w:object m:oMath m:oMathPara w:ruby")
        .signs("w:tab w:br w:sym w:noBreakHyphen w:softHyphen")
        // With a font of its own, whatever its run has.
        .itself("w:sym", "w:rFonts")
        .signs_like("w:ptab", "w:tab")
        .signs_like("w:cr", "w:br")
        .signs_by("w:footnoteReference w:endnoteReference w:commentReference", "w:id")
        .refers("w:footnoteReference w:endnoteReference w:commentReference w:commentRangeStart w:commentRangeEnd", "w:id")
        .signs("w:footnoteRef w:endnoteRef w:annotationRef w:separator w:continuationSeparator w:pgNum")
        .signs_by("w:fldChar", "w:fldCharType")
        .ends("w:p w:tc w:tr")
        .silent("w:pPr w:rPr w:tblPr w:tblGrid w:trPr w:tcPr w:sectPr w:sdtPr w:sdtEndPr w:customXmlPr w:tblPrEx")
        .single("w:pPr w:rPr w:tblPr w:tblGrid w:trPr w:tcPr w:sectPr w:sdtPr w:sdtEndPr w:sdtContent w:tblPrEx w:pgNumType w:body")
        .goes("w:sectPr")
        // The paragraph with the letter of a drop cap has a line as high as that.
        .turns("w:pPr", "w:framePr")
        .volatile("w:ins w:del w:moveFrom w:moveTo w:rPrChange w:pPrChange w:sectPrChange w:tblPrChange w:tblPrExChange w:trPrChange w:tcPrChange", "w:id")
        .volatile("w:tblGridChange w:cellIns w:cellDel w:cellMerge w:numberingChange", "w:id")
        .volatile("wp:docPr pic:cNvPr wps:cNvPr wpg:cNvPr", "id")
        .volatile(ranges, "w:id")
        .identity("w:p w:tr", "", "w14:paraId")
        .identity(ranges, "", "w:name")
        .identity("w:commentRangeStart w:commentRangeEnd", "", "w:id")
        .range("w:bookmarkStart", "w:bookmarkEnd", "w:id")
        .range("w:commentRangeStart", "w:commentRangeEnd", "w:id")
        .range("w:moveFromRangeStart", "w:moveFromRangeEnd", "w:id")
        .range("w:moveToRangeStart", "w:moveToRangeEnd", "w:id")
        .range("w:customXmlInsRangeStart", "w:customXmlInsRangeEnd", "w:id")
        .range("w:customXmlDelRangeStart", "w:customXmlDelRangeEnd", "w:id")
        .range("w:customXmlMoveFromRangeStart", "w:customXmlMoveFromRangeEnd", "w:id")
        .range("w:customXmlMoveToRangeStart", "w:customXmlMoveToRangeEnd", "w:id")
        .range("w:permStart", "w:permEnd", "w:id")
        .head("w:r", "w:rPr")
        .head("w:p", "w:pPr")
        .head("w:tc", "w:tcPr")
        .head("w:tr", "w:trPr")
        .head("w:tbl", "w:tblPr")
        .keys("w:footnote w:endnote w:comment", "w:id")
        .keys("w:style", "w:styleId")
        .keys("w:abstractNum", "w:abstractNumId")
        .keys("w:num", "w:numId")
        .keys("w:lvl w:lvlOverride", "w:ilvl")
        .keys("w:font w:compatSetting w:docVar", "w:name")
        .keys("w:tblStylePr w:headerReference w:footerReference", "w:type")
        .choice("wp:wrapNone wp:wrapSquare wp:wrapTight wp:wrapThrough wp:wrapTopAndBottom")
        .choice("w:cellIns w:cellDel w:cellMerge")
        // Two words for one side, and for a style nobody is shown.
        .choice("w:start w:left")
        .choice("w:end w:right")
        .choice("w:hidden w:semiHidden")
        .choice("w:equation w:comboBox w:date w:docPartObj w:docPartList w:dropDownList w:picture w:richText w:text w:citation w:group w:bibliography w14:checkbox")
        .order("w:rPr", "w:rStyle w:rFonts w:b w:bCs w:i w:iCs w:caps w:smallCaps w:strike w:dstrike w:outline w:shadow w:emboss w:imprint w:noProof w:snapToGrid w:vanish w:webHidden w:color w:spacing w:w w:kern w:position w:sz w:szCs w:highlight w:u w:effect w:bdr w:shd w:fitText w:vertAlign w:rtl w:cs w:em w:lang w:eastAsianLayout w:specVanish w:oMath")
        .order("w:pPr", "w:pStyle w:keepNext w:keepLines w:pageBreakBefore w:framePr w:widowControl w:numPr w:suppressLineNumbers w:pBdr w:shd w:tabs w:suppressAutoHyphens w:kinsoku w:wordWrap w:overflowPunct w:topLinePunct w:autoSpaceDE w:autoSpaceDN w:bidi w:adjustRightInd w:snapToGrid w:spacing w:ind w:contextualSpacing w:mirrorIndents w:suppressOverlap w:jc w:textDirection w:textAlignment w:textboxTightWrap w:outlineLvl w:divId w:cnfStyle w:rPr w:sectPr w:pPrChange")
        .order("w:tblPr", "w:tblStyle w:tblpPr w:tblOverlap w:bidiVisual w:tblStyleRowBandSize w:tblStyleColBandSize w:tblW w:jc w:tblCellSpacing w:tblInd w:tblBorders w:shd w:tblLayout w:tblCellMar w:tblLook w:tblCaption w:tblDescription w:tblPrChange")
        .order("w:trPr", "w:cnfStyle w:divId w:gridBefore w:gridAfter w:wBefore w:wAfter w:cantSplit w:trHeight w:tblHeader w:tblCellSpacing w:jc w:hidden w:ins w:del w:trPrChange")
        .order("w:tcPr", "w:cnfStyle w:tcW w:gridSpan w:hMerge w:vMerge w:tcBorders w:shd w:noWrap w:tcMar w:textDirection w:tcFitText w:vAlign w:hideMark w:cellIns w:cellDel w:cellMerge w:tcPrChange")
        .order("w:tblBorders w:tcBorders w:pBdr w:pgBorders w:tblCellMar w:tcMar", "w:top w:start w:left w:bottom w:end w:right w:insideH w:insideV w:tl2br w:tr2bl w:between w:bar")
        .order("w:sectPr", "w:headerReference w:footerReference w:footnotePr w:endnotePr w:type w:pgSz w:pgMar w:paperSrc w:pgBorders w:lnNumType w:pgNumType w:cols w:formProt w:vAlign w:noEndnote w:titlePg w:textDirection w:bidi w:rtlGutter w:docGrid w:printerSettings w:sectPrChange")
        .order("w:style", "w:name w:aliases w:basedOn w:next w:link w:autoRedefine w:hidden w:uiPriority w:semiHidden w:unhideWhenUsed w:qFormat w:locked w:personal w:personalCompose w:personalReply w:rsid w:pPr w:rPr w:tblPr w:trPr w:tcPr w:tblStylePr")
        .order("wp:anchor", "wp:simplePos wp:positionH wp:positionV wp:extent wp:effectExtent wp:wrapNone wp:wrapSquare wp:wrapTight wp:wrapThrough wp:wrapTopAndBottom wp:docPr wp:cNvGraphicFramePr a:graphic wp14:sizeRelH wp14:sizeRelV")
        .order("wp:inline", "wp:extent wp:effectExtent wp:docPr wp:cNvGraphicFramePr a:graphic")
        .order("pic:pic", "pic:nvPicPr pic:blipFill pic:spPr")
        .order("pic:blipFill", "a:blip a:srcRect a:tile a:stretch")
        .order("pic:spPr", "a:xfrm a:custGeom a:prstGeom a:noFill a:solidFill a:gradFill a:blipFill a:pattFill a:grpFill a:ln a:effectLst a:effectDag a:scene3d a:sp3d a:extLst")
        .order("w:styles", "w:docDefaults w:latentStyles w:style")
        .order("w:numbering", "w:numPicBullet w:abstractNum w:num w:numIdMacAtCleanup")
        .order("w:lvl", "w:start w:numFmt w:lvlRestart w:pStyle w:isLgl w:suff w:lvlText w:lvlPicBulletId w:legacy w:lvlJc w:pPr w:rPr")
        .order("w:abstractNum", "w:nsid w:multiLevelType w:tmpl w:name w:styleLink w:numStyleLink w:lvl")
        .order("w:settings", settings_order())
});
