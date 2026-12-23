#!/usr/bin/env python3
"""Prints what firl's screen says, from a `uiautomator dump` on stdin, to explain a failed Maestro flow.

🔒 Only sentences and the names of the elements are printed. Shorter texts are left out and only
counted, as one can be a secret word or a code (ADR 0069); so is everything in a tagged word field.
"""

import re
import sys
import xml.etree.ElementTree as ET

SENTENCE_WORDS = 3
SECRET_ID = re.compile(r"(word|type)-\d+$|code")


def lines(xml: str) -> list[str]:
    start, end = xml.find("<?xml"), xml.rfind("</hierarchy>")
    if start < 0 or end < 0:
        return ["(no screen could be read)"]
    out: list[str] = []

    def walk(node: ET.Element, secret: bool) -> None:
        name, text = node.get("resource-id", ""), node.get("text", "")
        secret = secret or bool(SECRET_ID.search(name)) or node.get("password") == "true"
        said = text if not secret and len(text.split()) >= SENTENCE_WORDS else f"({len(text)} letters)" if text else ""
        if name or said:
            out.append(f"{node.get('bounds', '')} {name} {said}".rstrip())
        for child in node:
            walk(child, secret)

    walk(ET.fromstring(xml[start : end + len("</hierarchy>")]), False)
    return out


if __name__ == "__main__":
    print("\n".join(lines(sys.stdin.read())))
