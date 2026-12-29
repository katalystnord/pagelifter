# PageLifter manual

PageLifter scans books with any camera looking down at them: you turn the pages, it takes a full-resolution photo of each spread. It then finds the pages, flattens their curve, crops them, reads the text and writes one searchable PDF.

This manual is also inside PageLifter: press **Help** in the top bar.

## Getting started

- The top bar is also the window's title bar: drag an empty part of it to move the window, double-click it to maximise or restore, and use the round buttons at its right to minimise, maximise or close. Drag the window's edges to resize it.
- Connect a webcam or document camera pointed straight down at the book. The dot by the camera name in the top bar turns green when the live picture runs.
- **Choosing the camera:** click the camera name in the top bar. The menu lists every camera found, with the size it shoots at; pick one and PageLifter switches to it and remembers it. **Look for cameras again** finds one plugged in later. A document camera with a still mode is driven directly: autofocus, and full-size stills without stopping the live view. Any other camera shoots at its largest size. Up to 4K the live view runs at that size and a shot is taken at once; a larger camera's live view runs smaller, and a shot switches it to its full size for one frame, which takes about 1.5 s while its exposure settles. **Focus** next to it shows what the camera can do: Auto and Manual for a camera with focus control, "fixed" for one without. Calibrate each camera (see **Camera calibration**) for true page sizes; until then PageLifter assumes the camera sees about 62 cm across.
- There is nothing to choose first. Each shot is split **automatically**: paper clearly wider than tall (an open book or magazine) becomes two pages, split at the spine; anything else one page. A book held with one page raised toward the camera still counts as two pages: that page looks much taller than the other, so the width is compared with the paper's usual height, not its tallest. If a shot comes out wrong, change it afterwards (see **One or two pages** below).
- Lay the book open on the mat, under the camera.
- Press **Capture** (bottom left), the **Space** key, or the camera's own button, if it has one, or turn on **Voice** and say "scan". Each capture is saved untouched in the project folder at full resolution.
- The project folder is created at the first capture, named after the **Project** title in the top bar. New projects go in ~/Documents/PageLifter, or in the folder you choose under **Save**.
- **Save** (top bar): there is nothing to press to keep your work, as everything is saved after every shot and change. The menu says so and shows the folder the project is in. There you can also give the project another title, **Move to another folder…**, **Save a copy in another folder…** (you go on working on the original), and **Choose the folder for new projects…**. Moving and copying wait until the project's pages are made.
- **Open…** (top bar) lists your projects, newest first, wherever you have put them (**Open from another folder…** at its end finds one it does not know): open one to look at it or to go on scanning it; new captures go at its end. **New project** starts another.
- **Photos taken elsewhere:** no camera is needed. With none connected, the live area says **No camera found** and has its own **Add photos…** button. Press **Add photos…** (there or in the top bar) and choose photos (JPEG, PNG or HEIC, an iPhone's own format) or a folder of them, or drop them on the window. Any camera or phone will do, as long as it looked down at the book. They are added at the end of the project in name order (IMG_9 before IMG_10) and made into pages like any shot. A phone photo is turned upright as the phone marked it. The book can lie on a dark mat or on a table: wood, cloth or a grey surface all work, best when the paper differs from it in colour or brightness. On wood, shaded paper (the gutter, gray bars in a table) is told from the wood by its hue. A closed book is found as a rectangle. When the picture leaves it in doubt, for example with a lamp's reflection on the table beside the book, an AI model on your computer is asked where the book in the middle is; that shot takes about 3 seconds longer. So keep the book near the middle of the picture. The writing is a second check: text is looked for in the whole picture, and if more than a tenth of it lies outside the pages found, the AI model is asked too. If it still does not fit, the **Pages** card says so in the warning color; check the outline then. Pages without text (drawings, photos) are found without this check. White paper on a white table is found by the page's edge instead (the thin shadow a sheet casts, the line of its cut edge), so light it from one side rather than straight above, and check the outline. Without a calibration, page sizes are approximate.

**Nothing is lost if PageLifter stops.** Every capture is written to the project folder the moment it is taken, and the page list is saved after every change. At the next start, PageLifter opens the project you were working on again with all its pages. If it stopped unexpectedly (a crash, a power cut), it says so, and a capture taken in the very last moment, before the page list was saved, is put back at the end.

**Voice** (bottom bar, next to Trigger): turn it on and say **"scan"** to capture, so both hands stay on the book. PageLifter listens on the camera's own microphone if it has one, otherwise the computer's; the small bar next to "Say “scan”" shows the sound it hears. It works with every trigger. The word is recognised on your computer; nothing is recorded or sent anywhere. Choose another microphone in **Settings → Voice**. Speak the word on its own; it is English "scan", so other words that start with it (scanning) can also capture.

**Trigger** (bottom bar):

- **Manual** takes a shot when you press.
- **Timer** takes one every few seconds, so you only turn pages; set the interval and press **Start timer**.
- **Auto page turn** captures by itself: turn the page, and once the new page lies still for a moment (0.7 s) it is captured. The status line follows along: "page moving…", then "hold still…". A hand that comes and goes without turning a page captures nothing, and neither does lifting the book away. Pages of plain text can look alike from above, so a turn is recognised by the movement, not by the new page looking different. If the book was only moved, a page may be captured twice; the page-number check lists repeats under **Pages to check**.

## The screen

- **Centre:** **Live** is the camera. **Page** is one captured page, large. **All pages** is every shot as a tile: by default what it became (its pages, flattened and cut out, or the photo until they are made), labelled **Shot N** with the book's page numbers it holds ("pages 3–4"). **Show: Photos** on its bar shows the shots as taken instead, to judge glare, hands or framing. Right-click a tile for its actions; with several selected, Move and Remove take them all.
- **Left of the page area, the rail: what goes in.** One button per step of reading a capture: **Calibration**, **Mat**, **Pages**, **Crop**, **Text** and **Capture**. Each folds out a card beside it with that step's settings and corrections. Press a button again, the card's **×** or Esc to fold it away. The keys **1**–**6** do the same. A dot on a button means its card has something to look at, such as no calibration yet or an outline that was not found.
- **Right panel: what comes out.** At the top, the finished pages of the selected capture, with their size, page numbers and any warnings. Below it, **Clean-up** (fingers painted out), **Output** (what each capture becomes, and how it is exported), **Image** (brightness, contrast and the page look) and the **Text** read from the page. Click a section's title to fold it away (or out again); PageLifter remembers which are folded.
- **Bottom bar:** Capture, Trigger, the calibration in use, the page count and **Export PDF**. Below it, a strip of thumbnails, ending with the **live camera** (outlined in green and marked LIVE: it is not a shot; it says where the next shot goes, and a click shows the live view full size). **Right-click a thumbnail** for that shot's actions: Open, Reshoot, Move earlier / later, Pages in this shot, Show in folder and Remove shot. **Follow newest** keeps the newest page selected. A dot on a thumbnail, and a word under it, shows a shot whose pages are not made yet: **making…** (orange), **waiting** (grey) or **failed** (red); no dot means done. While any are being made, **Making pages: N of M done** under Follow newest says how far it has come.
- **Photo to page** (Page view, under its bar): every step that makes the page from the photo, in order: **Calibration**, **Pages**, **Clean-up**, **Crop**, **Image**, **Text** and **Output**. Each says what it did to this page ("Pages: 2 made", "Crop: by hand", "Text: 412 words"); click one to open its controls, a card on the left or a section on the right.
- **Top bar:** project, camera (click it to choose another), focus, **Help** and **Settings**. Settings is for the program only (theme, voice, ruler); nothing in it changes the pages.

The cards and the right panel are about the selected capture, or the last one taken when none is selected. The card's title says which.

Zoom with the mouse wheel or the **−** / **+** buttons. Drag to pan. **Fit** shows the whole image. **100 %** shows one camera pixel per screen pixel. Double-click switches between the two.

## Capturing a book

- **Reshoot:** select a page, fold out **Capture** on the rail and press **Reshoot this page**. The next capture replaces it; the old photo is kept in the project folder.
- **Inserting:** while you look at an older page, new captures go *after it*. The Page view bar says so ("New captures go after page N"). Press **Add at end instead** to keep adding at the end.
- **Reordering:** in **All pages**, drag a shot to its place: a blue bar shows where it will land, and letting go moves it there (drag a selected shot to move all the selected ones together). Or right-click a shot (strip or All pages) and choose **‹ Move earlier** or **Move later ›**. Or, in **All pages**, select shots and press **‹ Move earlier** or **Move later ›**, or type a place after **to** and press **Move**. Several selected pages move together, in their order. If two pages were shot in the wrong order, **Pages to check** says so.
- **Removing:** in **All pages**, select pages and press **Remove**. Nothing is deleted: the photos move to captures/removed, and **Undo remove** puts them back.
- **Selecting in All pages:** click, Ctrl-click to add, Shift-click for a range. **Select all** (Ctrl+A), **Select none** (Esc). **Open** (Enter) shows a page large.

## How pages are made

### One or two pages

Each shot has its own choice, at the top of the **Pages** card (**Pages in this shot**) and in the Page view bar (**Pages**):

- **Automatic** (the usual): one or two pages, found from the paper. Clearly wider than tall (an open book or magazine) is two pages, split at the spine; anything else is one. Tall here is the paper's usual height, so a page held up toward the camera does not make a spread look like one page. Once made, the button says what it found: "Automatic: two pages".
- **Two pages:** an open book or magazine, always split at the spine.
- **One page:** one page or sheet, however wide.
- **Facing page:** a book shot one page at a time. Hold or tilt the open book so that one page faces the camera squarely (the other turns away); that page is kept and the other is left out. In Original the left-out page is shaded red and marked **Left out: turned away**. Use it when the book cannot lie open flat: by hand, or in a tilted cradle (see *Shooting one page at a time* below). Set it for **later shots** before you start, and shoot the left page, then the right, and turn.
- **As shot:** the photo exactly as taken. Nothing is found, flattened, cut out or turned. The text is still read and the page look still applies. Choose this to do all the processing in another program, such as ScanTailor.

A choice applies to the shot you are looking at, and that shot is made again. To use the same choice elsewhere, press **later shots** (the shots after this one and every shot taken from now on) or **every shot** (the whole project and every new shot) on the line below. **New shots:** under it says how the next shot will be split. Before the first shot, the Pages card offers the same choice for new shots. A shot whose split changes loses its crops and the turns set by hand, as its pages are new; a corrected outline is kept.

### Shooting one page at a time

A tight binding, or a book too precious to press open, rarely lies flat as a spread, and a page photographed at a slant comes out stretched. Shoot it one page at a time instead, with **Facing page** (above):

1. Choose **Facing page** in the Pages card and press **later shots**.
2. Tilt the book so the left page lies flat and faces the camera, the right page leaning up and away. Capture.
3. Tilt it the other way so the right page faces the camera. Capture. Turn the page and repeat.

Holding the book in your hands works (keep your thumbs on the margins). For long runs, a tilted cradle that rocks between the two positions does it hands-free: printable files and instructions are in `hardware/cradle/` in the source.

### Two pages in a shot

**Output** (right panel) chooses what a shot of two pages becomes:

- **Separate pages** (the usual): the steps below; the two pages are kept apart.
- **Whole spread:** the same steps, but the two flattened pages are kept together as one image, side by side. Page numbers are still read and checked for each half.

Changing Output makes every two-page shot again.

### Made again, by itself

Pages are made in the background when a shot is taken, and again by themselves whenever something that changes them is changed: a setting, a correction by hand, or a newer PageLifter that makes them better. There is nothing to start: the thumbnails' marks and **Making pages: N of M done** show where it is, and you can go on working meanwhile. Opening an older project remakes the shots made with other settings in the same way.

Each capture is processed in the background, in seconds:

1. **Find:** the page outline is found against the dark mat, and how far it is turned from its sides (or, when hands hold both sides, from its top and bottom edges). Only the page itself is kept: a coloured cover showing round it (a narrow band along the outline; a coloured picture printed to the paper's edge, such as a magazine cover's photo, is page and stays), the pages beneath where they show beyond the top page's edge, and the page stack's edges at the page's outer side (on a thick book up to about 4 cm of them, with later pages fanned out beyond) are left out. The two pages of a spread are then checked against each other: a book's outer margins are printed alike, so when one page's outer margin comes out much wider than the other's (more than 1.4 times), the pages fanned out beneath it are looked for there and the page is cut at the straight edge that brings the two margins nearest, so the page is cut along its own edge and its lines run straight there. Where a cloth cover lies over part of the page's edge, the edge is followed on under it without a step, and the page is cut a little inside it so no cloth shows: on such pages the top or bottom margin is about 2 mm narrower. Each page's top and bottom edge is then taken as one smooth curve, sharp only at the page's corners and at the spine: a ragged edge (a cloth cover's seam, frayed paper) no longer makes the outline, and the text with it, wobble. Within about 5 cm of the spine the edge may still bend more, as it does where the page dives into the gutter.
2. **Split:** for a book spread, the spine is found where the top and bottom edges dip toward each other (the gutter lies lowest), and the spread is split into a left and a right page. When one page is held up toward the camera, the gutter is where the flat page meets the raised one. **Original** shows the split: each page's area tinted and named (Page 1, Page 2), and the spine as a heavy green line with a grip at each end, labelled **Spine · drag an end, or the line**. If the split is in the wrong place, drag the line sideways to move it whole, or drag one grip to move just that end: the spine can lie at a slant, and the pages are then split along it (each page's flattening lines fan from its outer side to the slanted spine). The pages are made again, split where you let go, and the **Pages** card says "Spine: put by hand". Its crops are removed, as the pages have changed. **Automatic** there finds the spine again.
3. **Flatten:** see below.
4. **Cut out:** each page is cut out along its edges.
5. **Turn:** a page shot upside down is turned the right way up. The **Pages** card says so. A page that reads sideways is left as shot, since books print wide tables that way, and the Pages card points it out. To turn a page yourself, use **Turn left**, **Turn round** or **Turn right** under that page in the Pages card; the page is made again that way, and its crop is removed (it was drawn the other way round). **Automatic** hands the choice back to PageLifter.
6. **Read:** the text is recognised (see Text recognition).

**Correcting the outline.** If the page outline was found in the wrong place (the edge traced into a dark picture, or a strip of the page stack included), open the page in **Original**. The outline's four corners always have a handle there (the first is labelled **Corner · drag to correct the outline**): drag one. **Edit outline** in the Page view bar adds a handle in the middle of each edge as well:

- a **corner** is put where you let it go. The corners you have not put are then looked for again from it, which takes a few seconds: those that were wrong move to the book's corners, those that were right stay. Put each corner on the page's real corner; a side then runs straight from its top corner to its bottom corner, at a slant if the page lies at one. The top and bottom edges keep the curve they were found with, bent to run through their corners;
- a **side** handle moves both corners of that outer edge sideways;
- a **top or bottom** handle moves both corners of that edge up or down, keeping its curve.

A dashed line shows the outline as it will be while you drag, and a magnifier (×4, with a cross on the very point) shows the photo around the corner or spine end you are moving, so you can put it on the page's corner at any zoom. A corner you put stays exactly where you put it, even if the rest of the outline is found differently later. While the pages are made again, the outline and spine you left stay on show, dashed, labelled **Making the pages again…**, and the pointer over the photo shows that it is busy (you can go on working). **Undo correction** (Page view bar, next to Edit outline) takes back the last correction you made pages from (or Automatic), one at a time. **No pages are made while you do this:** the moves are only drawn on the photo, and the line under the view bar says how far it has come. When the outline is right, press **Make the pages** there. **Undo move** takes back the last move and **Discard** all of them. The pages are then made from the corrected outline and the **Pages** card says "Outline: corrected by hand", with **Automatic** to go back to the outline as found. The crops of those pages are removed. The edges' curves are what tell PageLifter how the page lifts, so moving one end of the top edge also changes the flattening. If an outline you put cannot be used, the Pages card says so and offers **Automatic**.

**Flattening.** An open book's page is curved like a sheet laid over a roll: it rises towards the spine. PageLifter uses the page's **top and bottom edges**. Where the paper lifts towards the camera, the page looks taller. Comparing that apparent height with the flat part gives the lift at each point across the page. PageLifter turns that into the paper's true surface and unrolls it to its real width. It does not use autofocus or a 3-D sensor: the camera only sees the page from above, and the edges are what reveal its shape. The **Original** view shows what was found: the outline, the spine and the flattening lines.

**Level text lines** (the **Pages** card, under Every page; on at first) then uses the printed text as a guide: printed lines run straight and level, and text columns stand upright. Each page is treated on its own, in three steps. If the text block sits turned on the paper (a fraction of a degree is common), the page is turned to it, and corners turned in from beyond the page are filled with the paper's colour. Then the page is shifted up and down, smoothly, until its lines are level. This catches what the edges cannot show, such as a page that bends more in its middle than along its top and bottom. Last, it is shifted sideways, smoothly, until the sides of its text columns (where the lines begin, and end in justified text) stand upright, because the outer part of a page often leans where the paper curls. The shifts fade out between the outermost text and the page's edges, so the edges stay where they were cut. Pages with fewer than four lines of text, and pages already level and upright, are left as they are. The Pages card says what was done: how many lines it was levelled by, how far it was turned, and how many column sides set it upright. Turning it off makes every page again.

**AI flattening** (the **Pages** card, under Every page) adds a second step: an AI model (AADD, run on your computer) looks at the flattened page and straightens the text lines that are still slightly curved, mostly near the spine. The page keeps its true size. It is off at first; turning it on makes every page again, and each page takes a little longer. The Pages card then says "flattened (edges + AI)".

**Fingers and holders.** Fingers or finger cots that hold the page down are found where they cross the page edge. Whole hands coming in from the edge of the photo are found by their skin colour, so the page keeps its own edges even when a palm lies on the margin; a hand printed on the page is left alone, as it does not reach the edge of the photo. They are painted out with the paper colour (**Paint out fingers**, under Clean-up in the right panel) and outlined in Original. A finger over text hides that text: reshoot the page.

**Finger cots removed with AI.** With **Remove finger cots with AI** (under Paint out fingers; on unless you turn it off), the yellow finger cots with black stripes are found by their stripes. A segmentation model on this computer outlines each cot and the hand wearing it, together with the orange light the cot throws on the page beside it, and an inpainting model fills in what they covered from the page around it: the margin, the page-stack edge, a photo printed to the edge. The page outline runs on under them as if they were not there. Clean-up then says, for example, "2 finger cots and the hands wearing them removed with AI", and Original still shows them, outlined. It takes about 10 s a spread, in the background (less with **Use the graphics card** in Settings). The fill is made by MI-GAN, or by LaMa once it is downloaded: it leaves no grey patches on the page-stack edge. Clean-up says which is in use and, while it is MI-GAN, has a **Download LaMa (208 MB)** button: LaMa comes from Hugging Face (Carve/LaMa-ONNX, Apache-2.0), the version tested, is checked against its checksum before use, and is kept in your data folder (on Linux ~/.local/share/pagelifter/models). The download shows its progress and can be stopped; then the pages are made again with LaMa. Bare fingers and cots without stripes are painted with the paper colour as before. The book's own cover, even in the same yellow, is left alone: it has no stripes. Text that lay under a cot is invented, not recovered: if the cot covered words, reshoot the page.

**Teach your holders** (**Mat** on the rail) and PageLifter also finds them where they lie wholly on the page, such as a clip or a weight:

1. Clear the mat completely and press **Measure empty mat**. Do this once for each camera calibration, since the arm height changes what the camera sees. The measured mat also shows when the camera has been moved since: whenever the mat is clear, the live view is compared with it every 10 seconds, and the line under the button says whether the camera is where it was (and when that was seen). If the mat looks larger or smaller, or shifted, a notice says so: calibrate again, then measure the empty mat again. This needs something in view that stays put, such as a table's grain, a mat's edge or a mark. A plain mat filling the whole view shows nothing to go by, and the line then says so; after moving such a camera, use **Check with the sheet** (Calibration card).
2. Lay the holders you use on the empty mat, only them and apart from each other, and press **Teach holders**. Each one is learned with its colours, size and length and listed with a colour swatch. **Forget** removes one.

Coloured holders work best: grey and black ones look like ink and are only followed in from the page edge. A printed picture in exactly the holder's colour and size could be taken for one; check the Original view if a page looks patched. Something in the holder's colour but much longer than it, such as a coloured book cover showing along the page's side, is not taken for one. (Holders taught before December 2026 have no length learned; an estimate from their size is used. Teach them again for the exact length.)

**Image** (right panel) sets how the finished pages look, on screen and in the PDF, for every page.

- **Brightness**, **Contrast**, **Saturation** (colour pages only) and **Sharpness**: drag a slider, or click it and use the arrow keys. The page in view and the preview at the top of the right panel follow at once; every page is made again when you let go (or a moment after the last key press). **Reset** puts all four back to 0.

- **Whiter paper:** makes the paper white and even. The paper's own colour (yellowed paper, the lamp's tint) and its shading are taken out, and the print is left as it is. Pictures are corrected the same way as the paper around them.
- **Remove specks:** takes out tiny dark marks (under 0.8 mm) on plain paper with no print within 2.5 mm: dust, dirt, flecks. They are filled with the paper around them. Dots on å, ä and ö, full stops and pictures are left alone.
- **Clean edges:** fills dark strips along a page's edges with the paper colour: mat left in the cut-out, or the shadow beside the page. Only grey strips count, and only where the strip keeps its width along the edge and ends in a sharp step up to the page. A picture running off the page is left alone, and so is colour printing from the next page. A strip deeper than 15 mm, or a tenth of the page, is left too.
- **Colour / Grey / Black and white:** black and white gives crisp text and the smallest files, but pictures become black-and-white dots.

The text is always read from the colour page, so the look never changes what is read. Changing the look is quick: the pages are remade from their colour copies (`pN.master.jpg` beside each page) without being read again.

## Viewing pages

- **Flattened / Original** (Page view bar): the pages as made, or the photo as shot, with what was found drawn on it.
- **Show text boxes on the page** (Text, in the right panel): outlines every word that was read.
- **Previous / Next**, or the arrow keys, step through the pages. Esc goes to All pages.

## Crop and reference page

- **Same size for every page** (top of the Crop card, on by default): the pages of a book are all one size, but each comes out of the camera a little different, as the open book lifts them by its own thickness and that thickness changes from front to back. With it on, every page is scaled by its height to the book's page height and set into the book's page width by its outer edge. The width is the widest page's, so no page loses anything; a narrower page gets more margin on its gutter side, filled with its own paper (colour and grain). The card shows the book's page size and how many pages it comes from; it is set once two pages are made and follows every page made after. **Line up the text** (under it, on by default): once a page's text is read (**Read the text**), the page is moved so its print sits where the print of the other pages does, instead of by its outer edge: the top of its text level with theirs, and the left edge of its text where the other pages on its side (left or right) have it. This is for books printed or trimmed a little unevenly, where the print wanders from sheet to sheet. A chapter opening keeps its foot, as with the reference. A page whose text is much wider or narrower than usual (side notes, a picture out in the margin) is only moved up or down. It needs at least three pages with text; a page is moved at most 8 mm, never so far that its print leaves the page, and what it uncovers is filled with its own paper. The card says how many pages were moved. The page view shows each page in the book's page, as it goes into the PDF and Export images.
- A page more than 8 % off the book's height, or more than 8 % wider than it (its outline was probably found wrong), is left as made; the card says how many. A page up to 15 % narrower is framed and padded at the spine: the fold of a thick book hides part of a page's gutter margin. A page you crop yourself keeps your crop. Off for loose documents, and for a whole spread kept as one image.
- **Crop:** fold out **Crop** on the rail. While the card is open, the page in view (Page view, Flattened; the card offers to show it) has crop handles: drag an edge or corner of a page, or drag inside to move the crop. The size is shown in mm. Fold the card away when done.
- With **Whole spread** (Output, right panel) a book spread is one image, so it has one crop round both pages; the spine is drawn as a dashed line. To crop each page on its own, choose **Separate pages**.
- While a shot is being made again (after a setting changed), its crop waits: the card says so, as the page's size may change.
- Crops are used in the PDF. The image and its text layer are cut together. The page itself is kept whole, so a crop can be changed or removed at any time (**Remove crop**, Crop card).
- **Reference page:** in the Crop card, press **Set as reference** on a page. Its size, as cropped, becomes the book's reference size.
- **Show the reference outline** (Crop card) draws that size as a dashed outline on the other pages, centred on their crop.
- **Crop to reference** crops one page to that size. **Crop every page to the reference** does the whole book. Adjust any page afterwards with Crop.
- **Line up the text with the reference** (under that button, on by default): the crop is placed by the page's text, so every page gets the reference's margins. Facing pages are mirrored, so the inner margin stays on the spine side. A chapter opening, which starts lower, is lined up by the foot of its text; a chapter's short last page by its top. Pages with no text read, or with the box unticked, are centred where their crop was. A crop never goes past the page's edge, so a page shot off-centre may keep a smaller margin on one side.

## Text recognition

PageLifter reads the text with PP-OCRv6, on your computer. Choose the **Language** in **Text** on the rail. What was read is in the right panel, under Text. Only that language's letters are read, so Swedish å, ä and ö are never mistaken for look-alikes from other languages. Changing the language reads every page again. The languages: Swedish, English, Danish, Norwegian, Finnish, Icelandic, German, Dutch, French, Spanish, Italian, Portuguese, Polish, Czech, Chinese and Japanese; Russian, Ukrainian, Belarusian, Bulgarian, Serbian (Cyrillic), Greek and Korean; **Any (no limit)** reads every script the main reader knows (more look-alike mistakes). The Cyrillic languages, Greek and Korean are read with a reader of their own (8, 8 and 13 MB), downloaded the first time one is chosen: the list says so, and the Text card has the **Download** button and its progress. Until it is downloaded the pages are made without their text, and once it is, every page's text is read with it. Arabic is not read yet. **Read the text (OCR)**, also in **Text**, switches reading off: pages are made faster and the PDF has the page images only, so it is not searchable. Switching it changes every page. **Copy text** copies a page's text.

**Page numbers.** The printed page number is read from each page's header or footer and shown under the page at the top of the right panel. Across the book, PageLifter checks that the numbers run on. A number is only trusted when a page close by agrees with it, so a year in a header is not mistaken for a page number. If a page is skipped or shot twice, it is listed under **Pages to check** (below). Pages without a number, such as chapter openings or plates, are passed over.

**Pages to check.** Each page is checked as it is read. Problems are listed in the bottom bar as **Pages to check: N**; click it for the list, and click an entry to open its page. Reshoot or delete pages until the list is empty. The same notes appear under the page at the top of the right panel.

- **Missing, repeated or swapped pages:** from the page numbers, above.
- **Glare:** the lamp's reflection shows on glossy paper as a bright, washed-out band over pictures or dark print. Shoot the page flatter, or put a polarising filter over the lamp.
- **Blurred text:** the text is soft (out of focus, or the book moved). The note gives the page's sharpness; sharp pages read about 0.40. Reshoot, and check the focus.

**Blank pages** (no text and next to no ink) are marked as blank under the page in the right panel. They stay in the PDF unless **Leave blank pages out of the PDF** is ticked under Output.

## Export PDF and images

**Export PDF** (bottom right) writes one searchable PDF of all pages, in order, into the project's output folder. Each page is the image with the recognised text laid invisibly over it, so you can search, select and copy. The page size is the page's real size when the camera is calibrated.

**Export images** writes every page as its own JPEG, in book order (0001.jpg, 0002.jpg, …), into a folder "*title* images" in the project's output folder. Each image carries its real resolution (dpi), so other programs know the page size. Crops and the page look are applied. Use it to finish the pages in another program:

- **ScanTailor does everything:** choose **As shot** for every shot (Pages card: **As shot**, then **every shot**), export the images, and open the folder in ScanTailor. It gets the untouched photos.
- **ScanTailor only finishes:** keep **Separate pages** (or **Whole spread**), and ScanTailor gets PageLifter's flattened pages.
- **Lossless:** tick **Lossless copies (PNG) for Export images** under Output. Each page is then also kept as a PNG, straight from flattening and before the Look, and Export images writes PNG files (0001.png, …) with their resolution and no JPEG loss. They take about 5 times the space, 4–7 MB a page. Turning it on makes every page again.

Each export replaces that folder.

## Camera calibration

The camera does not look exactly straight down, and its scale depends on how high the arm is. Calibration measures both with a printed sheet. Pages then come out at their true size, with the tilt removed. Fold out **Calibration** on the rail, or press the calibration button in the bottom bar.

1. **Save calibration sheet (PDF)** and print it at 100 % ("Actual size"). Both check bars on it must measure exactly 100 mm.
2. Lay it flat on the mat. A sheet of glass or plexiglass on top keeps it flat; make sure no light reflection lands on the dots. Press **Measure sheet**.
3. Move the sheet and press **Measure sheet again**: left, middle and right of the frame. The shots are combined.
4. Name it, for example after the arm position, and press **Save as new calibration**.

**One calibration per camera height.** Raising or lowering the arm changes the scale, so keep one calibration for each height and pick the one for where the arm is now. The bottom bar shows which one is in use.

**One set per camera.** A calibration belongs to the camera it was measured with. Choosing another camera in the top bar picks the calibration last used with that camera, or none if it has none yet. Calibrations from other cameras are listed under **Measured with other cameras**, where they can be deleted. Calibrations made before cameras were recorded are offered for every camera. The empty mat goes with the calibration, so each camera has its own; uncalibrated, each camera also keeps its own empty mat.

- **Each page keeps its calibration:** the one in use when it was taken. Switching calibration only affects new captures. A page's calibration (**This page**, at the top of the Calibration card) can be changed, for that page alone or with the pages after it.
- **Check with the sheet** (Calibration card) measures the sheet with every saved calibration and tells you which one fits the camera now.
- **Warning while scanning:** if a page comes out clearly taller or shorter than the pages before it, the page and the bottom bar say so. The arm has probably moved.

**Page-shape sheet.** At the bottom of the Calibration card, **Save page-shape sheet (PDF)** saves an A4 millimetre grid: bold lines every centimetre, and every centimetre square labelled with its column and row in cm. It tests how true the flattening is on a curved page. Print it at 100 % (10 cm along a bold line must measure 100 mm), lay it into an open book as one of its pages and shoot the spread as usual. You may trim it to the book's page size; the labels still say which square is which. On the flattened page the bold lines should come out straight, upright and 10 mm apart. Any bend, lean or squeeze shows how far the flattening is off and where. To measure it, open the **Pages** card on that shot and press **Read the page-shape sheet**. For each page it says how many centimetre lines it found, how far the upright and level lines lean and bend, the smallest and largest 1 cm gap each way, and how far off square the grid came out. A page without the sheet says so. Without a calibration the gaps are measured against the grid's own median, taken as 10 mm. Nothing is changed by reading.

## Ruler and Measure

With a calibration in use, the live view and the photos as shot can show a **millimetre grid on the mat**, with rulers along the top and left. The pointer's position is shown in mm. Turn it on or off with **Ruler overlay** in Settings.

**Measure** (next to the zoom controls): press it, then drag on the image to measure a distance in mm. Press it again to go back to panning.

**The ruler is exact at mat level only.** A page on top of a book is closer to the camera and looks larger: a 3 cm thick book reads about 7 % too big at a low arm position. The flattened pages do not have this problem, because flattening corrects for the lift.

## Settings and files

**Settings** (gear, top right) holds what is about the program, not the pages: the theme, the ruler, the graphics card and voice capture with its microphone. **Use the graphics card** (AI) runs the AI models (finger removal, text reading, page turning, AI flattening) on the graphics card through WebGPU, which is faster and makes the same pages; when no card can be used, the line under it says why and the CPU is used. Everything that changes the pages is on the rail (what goes in) or in the right panel (what comes out). PageLifter remembers your settings between runs: theme, language, Read the text, graphics card, Paint out fingers, Remove finger cots with AI, Level text lines, AI flattening, voice, ruler, trigger, timer, focus and the camera chosen. They are kept in ~/.config/pagelifter (settings.json and calibrations.json). **Open folder** at the bottom of Settings shows them.

A project folder holds captures (the untouched photos and the pages made from them), output (the PDFs) and project.json.

## Command line

PageLifter also makes pages without its window, for scripts and for many photos at once: **pagelifter --pages OUT_DIR PHOTO…** (JPEG, PNG or HEIC photos; one the camera marked as turned is turned upright, as in the app)

Each photo's pages go to a folder of the photo's name in OUT_DIR, as p1.jpg, p2.jpg and result.json (what was found). They are made as the app makes them with its default settings, using the active camera calibration when its size matches the photo. Options: **--ai** adds AI flattening; **--text English** (or another language from the Text card) also reads the text into p1.txt, p2.txt…; **--one-page** treats each photo as a single page. The exit status is 0 when every photo gave pages. **pagelifter --help** lists all of this. On Windows, run PageLifter.exe from a command prompt; on macOS the program is PageLifter.app/Contents/MacOS/pagelifter.

## Keyboard

Every shortcut is also a button on screen.

- **Space:** Capture.
- **← / →:** previous / next page (Page view).
- **Esc:** folds away a card on the rail; otherwise from Page view to All pages; in All pages, select none; closes Settings and Help.
- **1**–**6:** fold out (or away) the rail's cards: Calibration, Mat, Pages, Crop, Text, Capture.
- **Ctrl+A**, **Delete**, **Enter:** select all, remove, open (All pages).

## About and licence

PageLifter is made by Katalyst Nord. Copyright © 2026 Katalyst Nord.

PageLifter is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version.

PageLifter is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the GNU General Public License for more details. A copy is in the file LICENSE, and at https://www.gnu.org/licenses/gpl-3.0.html.

**Source code:** https://github.com/katalystnord/pagelifter. Anyone who passes PageLifter on, changed or not, must pass on its source code under the same licence.

**Built with:** the AI models in it (PP-OCRv6 and PP-LCNet from PaddlePaddle, AADD, SAM 2.1 from Meta, MI-GAN, LaMa, and the sherpa-onnx keyword spotter), ONNX Runtime and the Rust crates listed in THIRD-PARTY.md, each under its own licence (Apache-2.0, MIT and similar). Each model's folder holds its licence and notice.

**The name.** "PageLifter" is the name of Katalyst Nord's program. A changed version passed on by someone else should carry another name, so that nobody takes it for ours.
