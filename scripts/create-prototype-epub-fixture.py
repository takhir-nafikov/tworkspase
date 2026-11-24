from pathlib import Path
from zipfile import ZIP_DEFLATED, ZIP_STORED, ZipFile

root = Path(__file__).resolve().parents[1]
output = root / "prototype-fixtures" / "sample.epub"
output.parent.mkdir(parents=True, exist_ok=True)

files = {
    "META-INF/container.xml": """<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles><rootfile full-path="EPUB/package.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>""",
    "EPUB/package.opf": """<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="book-id" xml:lang="ru">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="book-id">urn:tworkspace:stage0:fixture</dc:identifier>
    <dc:title>Тестовая книга T Workspace</dc:title>
    <dc:language>ru</dc:language>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="chapter1" href="chapter1.xhtml" media-type="application/xhtml+xml"/>
    <item id="chapter2" href="chapter2.xhtml" media-type="application/xhtml+xml"/>
    <item id="style" href="style.css" media-type="text/css"/>
  </manifest>
  <spine><itemref idref="chapter1"/><itemref idref="chapter2"/></spine>
</package>""",
    "EPUB/nav.xhtml": """<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="ru">
  <head><title>Оглавление</title></head>
  <body><nav epub:type="toc"><h1>Оглавление</h1><ol>
    <li><a href="chapter1.xhtml">Глава первая</a></li>
    <li><a href="chapter2.xhtml">Глава вторая</a></li>
  </ol></nav></body>
</html>""",
    "EPUB/chapter1.xhtml": """<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="ru">
  <head><title>Глава первая</title><link rel="stylesheet" type="text/css" href="style.css"/></head>
  <body><h1>Глава первая</h1>
    <p>Проверка отображения EPUB: <strong>полужирный</strong>, <em>курсив</em> и обычный абзац.</p>
    <ul><li>Первый пункт</li><li>Второй пункт</li></ul>
    <p id="script-status">Скрипт должен быть заблокирован.</p>
    <script>document.getElementById('script-status').textContent = 'СКРИПТ ВЫПОЛНЕН';</script>
    <a href="chapter2.xhtml">Перейти к следующей главе</a>
  </body>
</html>""",
    "EPUB/chapter2.xhtml": """<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="ru">
  <head><title>Глава вторая</title><link rel="stylesheet" type="text/css" href="style.css"/></head>
  <body><h1>Глава вторая</h1><blockquote>Содержимое главы должно оставаться внутри книги и панели чтения.</blockquote></body>
</html>""",
    "EPUB/style.css": """body { font-family: Georgia, serif; line-height: 1.7; color: #273142; padding: 1rem; }
h1 { color: #315fca; border-bottom: 1px solid #d9e1f5; }
strong { font-weight: 700; } em { font-style: italic; }""",
}

with ZipFile(output, "w") as archive:
    archive.writestr("mimetype", "application/epub+zip", compress_type=ZIP_STORED)
    for name, contents in files.items():
        archive.writestr(name, contents.encode("utf-8"), compress_type=ZIP_DEFLATED)
