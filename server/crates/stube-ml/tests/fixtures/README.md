# Image test fixtures

## Golden photos

`golden/` holds the 12 photos of `tests/golden.rs`, all public domain or CC0 and without a
recognizable person. They come from Wikimedia Commons and were made smaller for the repository.
Replacing one means writing `golden-vectors.json` again (`tools/ml-export/README.md`).

| File | Source | Author | Licence |
| --- | --- | --- | --- |
| `beach-evening.jpg` | [Marina beach Chennai](https://commons.wikimedia.org/wiki/File:Marina_beach_Chennai.jpg) | Abinayasekar357 | CC0 1.0 |
| `beach-ocean.jpg` | [Beach and people](https://commons.wikimedia.org/wiki/File:Beach_and_people.jpg) | Reshmamohamed | CC0 1.0 |
| `birthday-cake.jpg` | [Birthday Cake](https://commons.wikimedia.org/wiki/File:Birthday_Cake.jpg) | Adam Monkhouse | Public domain |
| `car-arlington.jpg` | [Car - Arlington, MA](https://commons.wikimedia.org/wiki/File:Car_-_Arlington,_MA.jpg) | Daderot | CC0 1.0 |
| `car-mercedes.jpg` | [Car Photography](https://commons.wikimedia.org/wiki/File:Car_Photography.jpg) | Al Dorecl Sina | CC0 1.0 |
| `cat-domestic.jpg` | [Domestic Cat](https://commons.wikimedia.org/wiki/File:Domestic_Cat.jpg) | Halved sandwich | Public domain |
| `cat-socks.jpg` | [Socks the Cat](https://commons.wikimedia.org/wiki/File:Socks_the_Cat.jpg) | Barbara Kinney, US government | Public domain |
| `cat-tabby.jpg` | [Young tabby cat keeping watch](https://commons.wikimedia.org/wiki/File:Young_tabby_cat_keeping_watch.jpg) | W.carter | CC0 1.0 |
| `dog-lying.jpg` | [Dog lying on grass](https://commons.wikimedia.org/wiki/File:Dog_lying_on_grass.JPG) | Editor abcdef | CC0 1.0 |
| `dog-puppy.jpg` | [Dog123454](https://commons.wikimedia.org/wiki/File:Dog123454.jpg) | Sina | CC0 1.0 |
| `dog-resting.jpg` | [Dog resting on the grass](https://commons.wikimedia.org/wiki/File:Dog_resting_on_the_grass.jpg) | Joselodos | CC0 1.0 |
| `mountain-landscape.jpg` | [20190831 Montagne](https://commons.wikimedia.org/wiki/File:20190831_Montagne.jpg) | Gb89.2 | CC0 1.0 |

## Face photo

`faces/two-people.jpg` is Herbert Basedow's 1926 portrait, “Portrait of two men,”
from the National Museum of Australia collection. Wikimedia Commons marks it
public domain because its Australian copyright term expired:
<https://commons.wikimedia.org/wiki/File:Portrait_of_two_men,_photograph_by_H._Basedow.jpg>.

The YuNet detector used by its test is from OpenCV Zoo at commit
`48b10fa505aeb51fbd127fc20a31c7b8f590deda`; its MIT notice is alongside the
model under `tests/models/test-yunet-tiny-face@1/LICENSE`.
