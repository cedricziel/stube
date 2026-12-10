# Image test fixtures

## Golden image-text set

`tools/ml-reference/generate.py` uses the 12 images below for reference-vector
generation. The set covers the six categories in the image-text retrieval
acceptance scenario: dog, beach, birthday cake, mountain, cat, and car. Three
dog and three cat photographs provide multiple positive examples; the remaining
categories have one or two examples.

| File | Source | Licence / rights basis |
| --- | --- | --- |
| `dog-bo.jpg` | [Bo official portrait](https://commons.wikimedia.org/wiki/File:Bo_official_portrait.jpg) | US federal government work, public domain |
| `dog-fala.jpg` | [FDR and Fala](https://commons.wikimedia.org/wiki/File:FDR-Fala-White-House-1941.jpg) | US federal government work, public domain |
| `dog-barney.jpg` | [Barney](https://commons.wikimedia.org/wiki/File:Barney-20040908.jpg) | US federal government work, public domain |
| `cat-socks.jpg` | [Socks the Cat](https://commons.wikimedia.org/wiki/File:Socks_the_Cat.jpg) | White House photograph, public domain |
| `cat-larry.jpg` | [Larry the Cat](https://commons.wikimedia.org/wiki/File:Larry_the_Cat_-_May_2011.jpg) | White House photograph, public domain |
| `cat-domestic.jpg` | [Domestic Cat](https://commons.wikimedia.org/wiki/File:Domestic_Cat.jpg) | CC0 1.0 |
| `beach-uk.jpg` | [Beach in England](https://commons.wikimedia.org/wiki/File:Beach0113.jpg) | CC0 1.0, own work by Gohe007 |
| `beach-shore.jpg` | [On the beach](https://commons.wikimedia.org/wiki/File:On_the_beach0.jpg) | CC0 1.0, own work by Toshtemirova Mushtariy |
| `birthday-cake.jpg` | [Birthday Cake](https://commons.wikimedia.org/wiki/File:Birthday_Cake.jpg) | Public domain, released by Adam Monkhouse |
| `mountain-landscape.jpg` | [20190831 Montagne](https://commons.wikimedia.org/wiki/File:20190831_Montagne.jpg) | CC0 1.0, own work by Gb89.2 |
| `car-arlington.jpg` | [Car in Arlington, Massachusetts](https://commons.wikimedia.org/wiki/File:Car_-_Arlington,_MA.jpg) | CC0 1.0, own work by Daderot |
| `car-mercedes.jpg` | [Car Photography](https://commons.wikimedia.org/wiki/File:Car_Photography.jpg) | CC0 1.0, own work by Al Dorecl Sina |

The images are test inputs only; they are not installed or served by the worker.
The reference generator verifies model asset sizes and SHA-256 digests against
`models.lock` before inference. Its Python dependencies are pinned in
`tools/ml-reference/requirements.txt`.

## Face fixtures

Face-threshold tests use these government portraits:

| File | Source | Licence / rights basis |
| --- | --- | --- |
| `obama-senate.jpg` | [Barack Obama, 2005](https://commons.wikimedia.org/wiki/File:BarackObama2005portrait.jpg) | US Senate photograph, public domain |
| `obama-profile.jpg` | [Barack Obama profile](https://commons.wikimedia.org/wiki/File:Barack_Obama_profile_picture.jpg) | US federal government work, public domain |
| `trump-2017.jpg` | [Donald Trump, 2017](https://commons.wikimedia.org/wiki/File:Official_Portrait_of_President_Donald_Trump.jpg) | White House photograph, public domain |

`faces/two-people.jpg` is Herbert Basedow's 1926 portrait, “Portrait of two
men,” from the National Museum of Australia collection. Wikimedia Commons marks
it public domain because its Australian copyright term expired:
<https://commons.wikimedia.org/wiki/File:Portrait_of_two_men,_photograph_by_H._Basedow.jpg>.

The YuNet detector used by its test is from OpenCV Zoo at commit
`48b10fa505aeb51fbd127fc20a31c7b8f590deda`; its MIT notice is alongside the
model under `tests/models/test-yunet-tiny-face@1/LICENSE`.
