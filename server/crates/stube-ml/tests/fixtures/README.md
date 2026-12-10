# Face test fixture

`two-people.jpg` is Herbert Basedow's 1926 portrait, “Portrait of two men,”
from the National Museum of Australia collection. Wikimedia Commons marks it
public domain because its Australian copyright term expired:
<https://commons.wikimedia.org/wiki/File:Portrait_of_two_men,_photograph_by_H._Basedow.jpg>.

The YuNet detector used by its test is from OpenCV Zoo at commit
`48b10fa505aeb51fbd127fc20a31c7b8f590deda`; its MIT notice is alongside the
model under `tests/models/test-yunet-tiny-face@1/LICENSE`.

# Golden image fixtures

The photographs in `golden/` are Wikimedia Commons reproductions of public-domain
government photographs, except `cat-domestic.jpg`, which is CC0. Source pages and
the rights basis recorded by Commons are:

| File | Source | Licence / rights basis |
| --- | --- | --- |
| `dog-bo.jpg` | [Bo official portrait](https://commons.wikimedia.org/wiki/File:Bo_official_portrait.jpg) | US federal government work, public domain |
| `dog-fala.jpg` | [FDR and Fala](https://commons.wikimedia.org/wiki/File:FDR-Fala-White-House-1941.jpg) | US federal government work, public domain |
| `dog-barney.jpg` | [Barney](https://commons.wikimedia.org/wiki/File:Barney-20040908.jpg) | US federal government work, public domain |
| `cat-socks.jpg` | [Socks the Cat](https://commons.wikimedia.org/wiki/File:Socks_the_Cat.jpg) | White House photograph, public domain |
| `cat-larry.jpg` | [Larry the Cat](https://commons.wikimedia.org/wiki/File:Larry_the_Cat_-_May_2011.jpg) | White House photograph, public domain |
| `cat-domestic.jpg` | [Domestic Cat](https://commons.wikimedia.org/wiki/File:Domestic_Cat.jpg) | CC0 1.0 |
| `obama-senate.jpg` | [Barack Obama, 2005](https://commons.wikimedia.org/wiki/File:BarackObama2005portrait.jpg) | US Senate photograph, public domain |
| `obama-profile.jpg` | [Barack Obama profile](https://commons.wikimedia.org/wiki/File:Barack_Obama_profile_picture.jpg) | US federal government work, public domain |
| `biden-2009.jpg` | [Joe Biden, 2009](https://commons.wikimedia.org/wiki/File:FEMA_-_41717_-_Vice_President_Joe_Biden_-_Official_Portrait.jpg) | FEMA photograph, public domain |
| `biden-2021.jpg` | [Joe Biden, 2021](https://commons.wikimedia.org/wiki/File:Joe_Biden_presidential_portrait.jpg) | White House photograph, public domain |
| `trump-2017.jpg` | [Donald Trump, 2017](https://commons.wikimedia.org/wiki/File:Official_Portrait_of_President_Donald_Trump.jpg) | White House photograph, public domain |

The 12-image set includes the already documented two-person Basedow portrait under
`faces/two-people.jpg`. The images are test inputs only and are not installed or
served by the worker. `tools/ml-reference/generate.py` creates the numeric reference
manifest from the verified catalog assets; its Python dependencies are pinned in
that directory.
