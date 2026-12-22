# Velo PDF reader

On desktop, open a PDF in a chat or from Files. Velo displays the saved document in a separate native window. Use **Open externally** for the system reader or **Save a copy** to create a new file. A copy requires an unused destination name. **Download** exports to the Downloads directory and **Show in folder** reveals the download, or the original file before export.

- Scroll continuously through the document, choose a thumbnail or use the previous and next arrows, Page Up and Page Down.
- Press Ctrl+G or Command+G, or choose the page number, to jump to a page. Escape leaves the page field and returns focus to the reader.
- Use **Fit width**, **Fit page**, **+**, **−** and drag to pan. F11 toggles full screen and Escape closes the document.
- Press Ctrl+F or Command+F and enter text. Enter cycles through matching pages and wraps at the end. **Select text** opens a selectable text pane. Use the usual copy shortcut or **Copy page text**.
- Search depends on the PDF's Unicode text mappings. Scans have no searchable text unless OCR is already embedded. Text order and spacing may differ from the printed layout, especially in columns and tables. Search and copying use up to 128 KiB of text per page.

## Implementation and limits

The native desktop build links Hayro under the MIT license. Its Rust renderer supplies both page rasters and Unicode glyph mappings. This keeps the packaging independent of system PDF libraries, a separate PDFium build and browser runtimes. CMap and font notices are in THIRD-PARTY-NOTICES.txt. The web build retains the platform file handler.

Each request starts the same executable in an early-return worker mode before application setup. Only the selected local file bytes, requested page, resolution and search term enter the request. No viewer plugin, URL, embedded action or script is executed. Document bytes and search terms pass over an anonymous pipe. Page dimensions determine the full scroll extent before individual page images arrive. The viewer creates elements only for visible sheets and keeps the visible sheets, one neighboring page on either side and nearby thumbnails. Replacing the request cancels its task. The worker exits after the request. Opening an uncached page rereads the saved file.

The worker sets a 640 MiB process memory limit with a Windows Job Object or a Unix address-space limit. The parent applies a 15 second timeout and a 40 MiB response limit. It accepts local files up to 128 MiB, up to 20,000 pages, and rasterizes the longest edge at up to 2,800 pixels. A password prompt, editing, OCR, embedded forms and active links are outside the reader's capabilities. Operating system rights are inherited from the parent, so process isolation limits faults and resource use but does not provide an OS permissions sandbox.

Run the synthetic tests with `cargo test -p velo-gui --all-features platform::pdf`. They construct a two-page PDF locally, exercise search, inspect raster dimensions and pixels, and reject malformed input and truncated responses.

## Synthetic Windows review

Run the existing desktop review test with its normal synthetic settings and set VELO_REVIEW_PDF to one of these values.

| Value | Reader state |
| --- | --- |
| 1 | First page of an illustrated two-page studio guide |
| width | First page fitted to the available width |
| search | Second page after finding the word Gallery, with selectable text |

This Windows test uses the real reader and Hayro rasterizer. The test executable has a different entry point, so its background executor processes only the generated fixture in-process. Verify the production child process separately with the regular executable. File export, reveal and external opening require a real saved PDF and are outside this fixture.
