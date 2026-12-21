# 내장 사전의 출처와 라이선스

key2gksrmf의 번역 렌즈는 아래 자료를 고쳐 만든 사전을 실행 파일에 포함한다. 자료는 모두 `make_dict.py`로 다시 만들 수 있다.

## ja_words.tsv, en_words.tsv

- 출처: 한국어 위키낱말사전(<https://ko.wiktionary.org>)의 일본어·영어 표제어. 기여자 목록은 각 표제어의 역사 문서에 있다
- 추출본: kaikki.org / wiktextract (<https://kaikki.org/kowiktionary/>)
- 라이선스: [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/deed.ko). 이 파일도 같은 라이선스로 배포한다
- 바꾼 점: 표제어마다 첫 번째 짧은 뜻만 남기고, 글자 풀이와 문법 설명 항목을 뺐다. 영어 형용사의 뜻은 기본형(-하다)으로 바꿨다

## ja_hanja.tsv

- 출처: Unicode Han Database (Unihan)의 `kHangul`, `kJapaneseOldVariant` (<https://www.unicode.org/charts/unihan.html>)
- 바꾼 점: 일본어 문자 집합에 있는 한자만 골라 음 하나씩 남기고, 일부 음을 손으로 골랐다
- 라이선스: Unicode License V3 (아래 전문)

## ja_extra.tsv, en_extra.tsv

이 프로젝트에서 직접 쓴 보충 사전이다.

## Unicode License V3

```
UNICODE LICENSE V3

COPYRIGHT AND PERMISSION NOTICE

Copyright © 1991-2026 Unicode, Inc.

NOTICE TO USER: Carefully read the following legal agreement. BY
DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING DATA FILES, AND/OR
SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE
TERMS AND CONDITIONS OF THIS AGREEMENT. IF YOU DO NOT AGREE, DO NOT
DOWNLOAD, INSTALL, COPY, DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.

Permission is hereby granted, free of charge, to any person obtaining a
copy of data files and any associated documentation (the "Data Files") or
software and any associated documentation (the "Software") to deal in the
Data Files or Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, and/or sell
copies of the Data Files or Software, and to permit persons to whom the
Data Files or Software are furnished to do so, provided that either (a)
this copyright and permission notice appear with all copies of the Data
Files or Software, or (b) this copyright and permission notice appear in
associated Documentation.

THE DATA FILES AND SOFTWARE ARE PROVIDED "AS IS", WITHOUT WARRANTY OF ANY
KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF
THIRD PARTY RIGHTS.

IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE
BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL INDIRECT OR CONSEQUENTIAL DAMAGES,
OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS,
WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THE DATA
FILES OR SOFTWARE.

Except as contained in this notice, the name of a copyright holder shall
not be used in advertising or otherwise to promote the sale, use or other
dealings in these Data Files or Software without prior written
authorization of the copyright holder.
```
