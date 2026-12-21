"""번역 렌즈의 내장 사전(ja_words.tsv, ja_hanja.tsv, en_words.tsv)을 공개 데이터로 다시 만든다.

앱을 빌드할 때는 실행하지 않는다. 사전을 갱신할 때만 쓴다.

    python make_dict.py <원본을 받을 폴더>

- ja_words.tsv, en_words.tsv: 한국어 위키낱말사전의 일본어·영어 표제어 (CC BY-SA)
- ja_hanja.tsv: Unicode Unihan의 한자음
- ja_extra.tsv, en_extra.tsv: 손으로 쓴 보충 사전. 이 스크립트가 만들지 않으며 위 파일보다 우선한다.
출처와 라이선스는 LICENSE.md 참고.
"""

import json
import re
import sys
import urllib.parse
import urllib.request
import zipfile
from pathlib import Path



def wiktionary_url(language: str) -> str:
    name = urllib.parse.quote(language)
    return f"https://kaikki.org/kowiktionary/{name}/kaikki.org-dictionary-{name}.jsonl"


UNIHAN_URL = "https://www.unicode.org/Public/UCD/latest/ucd/Unihan.zip"

OUT = Path(__file__).resolve().parent

# 글자 풀이나 문법 설명이라 낱말 뜻으로 쓸 수 없는 품사
SKIP_POS = {"unknown", "stem", "character", "symbol", "particle", "suffix", "prefix",
            "proverb", "name", "abbrev", "phrase"}
# 뜻이 아니라 설명인 풀이
NOT_A_MEANING = re.compile(r"낱말은|하나$|문자|표기|쓰임|준말|줄임말|높임말|말$|것$|가나")
# 한자음이 여럿일 때 일본어 낱말에서 주로 맞는 쪽
READINGS = {"更": "갱", "車": "차", "率": "률", "楽": "락", "画": "화", "殺": "살", "復": "복",
            "度": "도", "切": "절", "識": "식", "不": "불", "済": "제", "数": "수", "降": "강",
            "金": "금", "北": "북", "宿": "숙", "省": "성", "説": "설", "易": "이", "悪": "악",
            "見": "견", "行": "행", "参": "참", "暴": "폭", "便": "편", "布": "포", "読": "독",
            "洞": "동", "糖": "당", "丹": "단", "則": "칙", "索": "색", "塞": "색", "辰": "진",
            "拓": "척", "沈": "침", "什": "십", "狀": "상", "状": "상", "刺": "자", "茶": "차",
            "合": "합", "個": "개", "箇": "개", "働": "동", "単": "단", "内": "내", "示": "시",
            "食": "식", "十": "십", "分": "분", "弁": "변", "予": "예", "台": "대", "芸": "예",
            "欠": "결", "缶": "관", "糸": "사", "余": "여", "証": "증", "体": "체", "党": "당",
            "号": "호", "万": "만", "礼": "례", "蔵": "장", "双": "쌍", "当": "당", "点": "점"}


def fetch(url: str, folder: Path, name: str) -> Path:
    path = folder / name
    if not path.exists():
        urllib.request.urlretrieve(url, path)
    return path


def meaning(gloss: str) -> str | None:
    """풀이에서 첫 번째 짧은 뜻만 남긴다."""
    previous = None
    while previous != gloss:
        previous = gloss
        gloss = re.sub(r"\([^()]*\)|\[[^\[\]]*\]|（[^（）]*）|«[^»]*»|『[^』]*』|《[^》]*》", "", gloss)
    for part in re.split(r"[,;./:·、。；，]", gloss):
        part = re.sub(r"[~…'\"‘’“”`]", "", part)
        part = re.sub(r"\s+", " ", part).strip()
        if part:
            break
    else:
        return None
    part = re.sub(r"(?<=..)(하는|하기)$", "", part)  # 存在 "존재하는" → "존재"
    if not re.fullmatch(r"[가-힣]+( [가-힣]+){0,2}", part) or len(part) > 12:
        return None
    return None if NOT_A_MEANING.search(part) else part


def is_japanese(word: str) -> bool:
    return bool(re.fullmatch(r"[ぁ-ゖァ-ヺー々〆一-鿿]+", word))


def entry(word: str, pos: str, ko: str) -> tuple[str, str] | None:
    """(종류, 뜻). 종류는 LICENSE.md 옆 ja_extra.tsv 첫머리의 설명과 같다."""
    if pos == "verb":
        return ("v", ko) if ko.endswith("다") else None
    if pos == "adj":
        if word.endswith("い") and ko.endswith("다"):
            return ("a", ko)
        if ko.endswith("한"):
            return ("d", ko[:-1] + "하다")
        return ("d", ko) if ko.endswith("다") else ("n", ko)
    return None if ko.endswith("다") and len(ko) > 2 else ("n", ko)


def build_words(source: Path) -> dict[str, tuple[str, str]]:
    words: dict[str, tuple[str, str]] = {}
    for line in source.open(encoding="utf-8"):
        item = json.loads(line)
        word, pos = item["word"], item.get("pos", "")
        if pos in SKIP_POS or word in words or not is_japanese(word):
            continue
        # 짧은 히라가나는 조사·활용 어미와 구별되지 않는다 (필요한 것은 ja_extra.tsv에 있다)
        if re.fullmatch(r"[ぁ-ゖー]{1,2}", word):
            continue
        for sense in item.get("senses", []):
            ko = next(filter(None, map(meaning, sense.get("glosses", []))), None)
            found = ko and entry(word, pos, ko)
            if found:
                words[word] = found
                break
    return words


def adjective_base(ko: str) -> str | None:
    """꾸미는 꼴을 기본형으로 (확실한 → 확실하다, 새로운 → 새롭다, 기본적인 → 기본적이다)."""
    if ko.endswith("다") and not ko.endswith("하다"):
        return None
    if ko.endswith("하다"):
        return ko
    if ko.endswith("한"):
        return ko[:-1] + "하다"
    if ko.endswith("적인"):
        return ko[:-1] + "이다"
    if ko.endswith(("있는", "없는")):
        return ko[:-1] + "다"
    if len(ko) > 2 and ko.endswith("운") and (ord(ko[-2]) - 0xAC00) % 28 == 0:
        return ko[:-2] + chr(ord(ko[-2]) + 17) + "다"
    return None


def build_english(source: Path) -> dict[tuple[str, str], str]:
    words: dict[tuple[str, str], str] = {}
    for line in source.open(encoding="utf-8"):
        item = json.loads(line)
        word, kind = item["word"], {"noun": "n", "verb": "v", "adj": "a", "adv": "r"}.get(item.get("pos"))
        # 한두 글자 낱말은 글자 이름·기호가 대부분이다
        if not kind or (word, kind) in words or not re.fullmatch(r"[a-z]{3,}(-[a-z]+)*", word):
            continue
        for sense in item.get("senses", []):
            ko = next(filter(None, map(meaning, sense.get("glosses", []))), None)
            if ko and kind == "a":
                ko = adjective_base(ko)
            if not ko or (kind == "v" and not ko.endswith("다")) or (kind in "nr" and ko.endswith("다")):
                continue
            words[word, kind] = ko
            break
    return words


def build_hanja(source: Path) -> dict[str, str]:
    hangul: dict[str, str] = {}
    old_form: dict[str, str] = {}
    with zipfile.ZipFile(source) as archive:
        for name in ("Unihan_Readings.txt", "Unihan_Variants.txt"):
            for line in archive.read(name).decode("utf-8").splitlines():
                cells = line.split("\t")
                if len(cells) != 3:
                    continue
                char = chr(int(cells[0][2:], 16))
                if cells[1] == "kHangul":
                    # "갱:0E 경:0E" 꼴. 교육용(E) 음을 먼저 고른다
                    readings = [r.split(":") for r in cells[2].split()]
                    readings.sort(key=lambda r: "E" not in r[1])
                    hangul[char] = readings[0][0]
                elif cells[1] == "kJapaneseOldVariant":
                    old_form[char] = chr(int(cells[2].split()[0][2:], 16))
    for new, old in old_form.items():
        if old in hangul:
            hangul.setdefault(new, hangul[old])
    hangul.update(READINGS)

    def used_in_japan(char: str) -> bool:
        try:
            char.encode("cp932")
            return True
        except UnicodeEncodeError:
            return False

    return {c: k for c, k in hangul.items() if used_in_japan(c)}


def write(name: str, lines: list[str]) -> None:
    (OUT / name).write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    print(f"{name}: {len(lines)}줄")


def main() -> None:
    folder = Path(sys.argv[1])
    words = build_words(fetch(wiktionary_url("일본어"), folder, "ja.jsonl"))
    english = build_english(fetch(wiktionary_url("영어"), folder, "en.jsonl"))
    hanja = build_hanja(fetch(UNIHAN_URL, folder, "Unihan.zip"))
    write("ja_words.tsv", [f"{w}\t{kind}\t{ko}" for w, (kind, ko) in sorted(words.items())])
    write("en_words.tsv", [f"{w}\t{kind}\t{ko}" for (w, kind), ko in sorted(english.items())])
    by_reading: dict[str, list[str]] = {}
    for char, ko in sorted(hanja.items()):
        by_reading.setdefault(ko, []).append(char)
    write("ja_hanja.tsv", [f"{ko}\t{''.join(chars)}" for ko, chars in sorted(by_reading.items())])


if __name__ == "__main__":
    main()
