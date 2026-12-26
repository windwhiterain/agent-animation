"""Every Microsoft Rocketbox `_facial` avatar, pinned by sha256.

Generated from `microsoft/Microsoft-Rocketbox` at commit
0943055db6ec570bcef9f2c8b41c9e5467c808f9 (its recursive tree for the source
paths, and the files it pins, cached under `.dev/open-asset-cache/`).
`fetch_open_assets.py` appends this list to its `ASSETS`; the hand-written
`rocketbox` entry for `Female_Adult_13` is the avatar it leaves out.

Each of the 114 avatars is its `Export/<Name>_facial.fbx` — the mesh with its
face shape keys, on the shared 80-joint `Bip01` skeleton — plus every base
colour map under that avatar's `Textures/` (`*_color*.tga`: body, head,
opacity, and the props its material refers to). Normal and specular maps are
not carried: the renderer reads only `UsdPreviewSurface` base colour. Names are
the source's own: `name` is the fetch selector (`rocketbox_<Name lowercase>`);
the folder and stage use the source avatar name.
"""

ROCKETBOX = "microsoft/Microsoft-Rocketbox"
ROCKETBOX_COMMIT = "0943055db6ec570bcef9f2c8b41c9e5467c808f9"


def _urls(path):
    return [
        f"https://cdn.jsdelivr.net/gh/{ROCKETBOX}@{ROCKETBOX_COMMIT}/{path}",
        f"https://raw.githubusercontent.com/{ROCKETBOX}/{ROCKETBOX_COMMIT}/{path}",
    ]


ROCKETBOX_ASSETS = [
    {
        "name": "rocketbox_business_female_01",
        "source": {
            "path": "Assets/Avatars/Professions/Business_Female_01/Export/Business_Female_01_facial.fbx",
            "sha256": "bf886b61087bf494431c5124bffe2f3d2cb80887fd19daeaec19abb72ae14868",
            "urls": _urls("Assets/Avatars/Professions/Business_Female_01/Export/Business_Female_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Business_Female_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Business_Female_01/Textures/f014_body_color.tga",
                "sha256": "168c58454bf7c28171c6f4bf2e7be2106bd0285aea576ff4076a2168d8d97aec",
                "urls": _urls("Assets/Avatars/Professions/Business_Female_01/Textures/f014_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Business_Female_01/Textures/f014_head_color.tga",
                "sha256": "8a4f4762f69b67a4f40e80436b66e359d319606874895e0e02e51aba15a9ffd2",
                "urls": _urls("Assets/Avatars/Professions/Business_Female_01/Textures/f014_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Business_Female_01/Textures/f014_opacity_color.tga",
                "sha256": "2bbcf46ac04f0e913e06e36c90a7d53198c7db99d614c70dca80f0d1a95d8390",
                "urls": _urls("Assets/Avatars/Professions/Business_Female_01/Textures/f014_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Business_Female_01/Business_Female_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_business_female_02",
        "source": {
            "path": "Assets/Avatars/Professions/Business_Female_02/Export/Business_Female_02_facial.fbx",
            "sha256": "04dcae60a2386a2e2b2799aeafc6335c532db7c4b322db3e50fbea4b056556a6",
            "urls": _urls("Assets/Avatars/Professions/Business_Female_02/Export/Business_Female_02_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Business_Female_02/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Business_Female_02/Textures/f015_body_color.tga",
                "sha256": "60b84f3ba5315a76d324569e4ebee6d6bd7a461344158e5b0ef782d667db8285",
                "urls": _urls("Assets/Avatars/Professions/Business_Female_02/Textures/f015_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Business_Female_02/Textures/f015_glasses_opacity_color.tga",
                "sha256": "f9ece0a65d4771eaf9b6db864bb5898519f84fc23345ad0fa05b9dadb47d3555",
                "urls": _urls("Assets/Avatars/Professions/Business_Female_02/Textures/f015_glasses_opacity_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Business_Female_02/Textures/f015_head_color.tga",
                "sha256": "0df4e3f107cb1b06576894617121e53642e5b2d480b88c2a321ba2c4632a1014",
                "urls": _urls("Assets/Avatars/Professions/Business_Female_02/Textures/f015_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Business_Female_02/Textures/f015_opacity_color.tga",
                "sha256": "15cff3cd49521da8679ee0087c8aa2b8414c2b3a0cc9ec775c5225ef1dec6b81",
                "urls": _urls("Assets/Avatars/Professions/Business_Female_02/Textures/f015_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Business_Female_02/Business_Female_02.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_business_female_03",
        "source": {
            "path": "Assets/Avatars/Professions/Business_Female_03/Export/Business_Female_03_facial.fbx",
            "sha256": "20210d05e7e4d2ca368f3605ce91e0d552a7ba74659f09f0add1f0b9bbe27bdc",
            "urls": _urls("Assets/Avatars/Professions/Business_Female_03/Export/Business_Female_03_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Business_Female_03/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Business_Female_03/Textures/f016_body_color.tga",
                "sha256": "25876a06194932b7e36d5b10cf123e6f317e8055dd335690851d23812cf916ea",
                "urls": _urls("Assets/Avatars/Professions/Business_Female_03/Textures/f016_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Business_Female_03/Textures/f016_head_color.tga",
                "sha256": "cd7b9b7fa318866143cb1c5b118455545e36b5ef3cd86155f4096bcacfe2f4e2",
                "urls": _urls("Assets/Avatars/Professions/Business_Female_03/Textures/f016_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Business_Female_03/Textures/f016_opacity_color.tga",
                "sha256": "b474fbbead89fbbecf6d05d152295c5fe9e1dab2cc0c76aa7ab49d5da70b24f8",
                "urls": _urls("Assets/Avatars/Professions/Business_Female_03/Textures/f016_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Business_Female_03/Business_Female_03.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_business_female_04",
        "source": {
            "path": "Assets/Avatars/Professions/Business_Female_04/Export/Business_Female_04_facial.fbx",
            "sha256": "3f2365c9e74c9c341d6656b80ce512f4131a5fa6450057d6ffe07a637134e00e",
            "urls": _urls("Assets/Avatars/Professions/Business_Female_04/Export/Business_Female_04_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Business_Female_04/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Business_Female_04/Textures/f020_body_color.tga",
                "sha256": "5bf0a4789c1bd3f73c63062c68dacc70c09144b0be48c08095e35ddbbb6f060a",
                "urls": _urls("Assets/Avatars/Professions/Business_Female_04/Textures/f020_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Business_Female_04/Textures/f020_head_color.tga",
                "sha256": "b2ea878de23e30d80ce5a1097b1a51b3736a4deee4c6b20dc8b3c996ac9a91a5",
                "urls": _urls("Assets/Avatars/Professions/Business_Female_04/Textures/f020_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Business_Female_04/Textures/f020_opacity_color.tga",
                "sha256": "d6bb4ddde05c1dcddd829db99e0f0ef4416d05cdb94e1e6770779724aa3f696f",
                "urls": _urls("Assets/Avatars/Professions/Business_Female_04/Textures/f020_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Business_Female_04/Business_Female_04.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_business_male_01",
        "source": {
            "path": "Assets/Avatars/Professions/Business_Male_01/Export/Business_Male_01_facial.fbx",
            "sha256": "b67ec2bf6ed22c8b9401ce4f528de1b87632514db6d90225f54be2f78d712a0c",
            "urls": _urls("Assets/Avatars/Professions/Business_Male_01/Export/Business_Male_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Business_Male_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Business_Male_01/Textures/m005_body_color.tga",
                "sha256": "d60e18359910606900af6a5eff1aeb46b7e4dcbe981964af53be4a9342e17c14",
                "urls": _urls("Assets/Avatars/Professions/Business_Male_01/Textures/m005_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Business_Male_01/Textures/m005_head_color.tga",
                "sha256": "a0f95b2f4b17b92c6c0bd21c2a76ae7e2b561f6623c33ef3e83c35dba75d210a",
                "urls": _urls("Assets/Avatars/Professions/Business_Male_01/Textures/m005_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Business_Male_01/Textures/m005_opacity_color.tga",
                "sha256": "7793ea45a31c2153cf1ef7319ce67c60fd6c84d59767ceb3e9f7f88160a720d9",
                "urls": _urls("Assets/Avatars/Professions/Business_Male_01/Textures/m005_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Business_Male_01/Business_Male_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_business_male_02",
        "source": {
            "path": "Assets/Avatars/Professions/Business_Male_02/Export/Business_Male_02_facial.fbx",
            "sha256": "05421c5f48366cafd00a1186e0f044276439719211a3c0777cb6e75adcbd52c2",
            "urls": _urls("Assets/Avatars/Professions/Business_Male_02/Export/Business_Male_02_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Business_Male_02/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Business_Male_02/Textures/m008_body_color.tga",
                "sha256": "63155667b314dd4a3352dd6652ff47ac007010468c020fb4ae9cc7ed5b6c8065",
                "urls": _urls("Assets/Avatars/Professions/Business_Male_02/Textures/m008_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Business_Male_02/Textures/m008_head_color.tga",
                "sha256": "4a8a1591ef002a79518913fe47f33018341886bc956096a6f63f9fdace4b478b",
                "urls": _urls("Assets/Avatars/Professions/Business_Male_02/Textures/m008_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Business_Male_02/Textures/m008_opacity_color.tga",
                "sha256": "a17361aecc6a53a6b0cede4bebddb36f3a8cb67ed6f469814d5a511e2eef4dd2",
                "urls": _urls("Assets/Avatars/Professions/Business_Male_02/Textures/m008_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Business_Male_02/Business_Male_02.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_business_male_03",
        "source": {
            "path": "Assets/Avatars/Professions/Business_Male_03/Export/Business_Male_03_facial.fbx",
            "sha256": "f6fa4873d9f4a923fef7e6174556cbc0b9c7e70f214779fd93cfa8674614970d",
            "urls": _urls("Assets/Avatars/Professions/Business_Male_03/Export/Business_Male_03_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Business_Male_03/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Business_Male_03/Textures/m020_body_color.tga",
                "sha256": "fc5b3f2b9f54c720365b6f7feffe48e6a3bf8b923087a1b9983ce9304f4030f6",
                "urls": _urls("Assets/Avatars/Professions/Business_Male_03/Textures/m020_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Business_Male_03/Textures/m020_head_color.tga",
                "sha256": "a2991d6c6a313ed9e8483ba94e0d5fc16c981a09873a792adebde5b8736bc3c5",
                "urls": _urls("Assets/Avatars/Professions/Business_Male_03/Textures/m020_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Business_Male_03/Textures/m020_opacity_color.tga",
                "sha256": "bdf589201336169ca659fac8652fc2b4105fc1634363a5cc461c8a8fa32679a2",
                "urls": _urls("Assets/Avatars/Professions/Business_Male_03/Textures/m020_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Business_Male_03/Business_Male_03.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_business_male_04",
        "source": {
            "path": "Assets/Avatars/Professions/Business_Male_04/Export/Business_Male_04_facial.fbx",
            "sha256": "af940f866c1bc087c816999fd68941b9b370ed36084bf54b80a0ff3985c47e70",
            "urls": _urls("Assets/Avatars/Professions/Business_Male_04/Export/Business_Male_04_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Business_Male_04/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Business_Male_04/Textures/m015_body_color.tga",
                "sha256": "cb5e2a26dbd67f2ebe4cae00c204d5740f17c3eeec3dd1376568df9f26f49ba6",
                "urls": _urls("Assets/Avatars/Professions/Business_Male_04/Textures/m015_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Business_Male_04/Textures/m015_head_color.tga",
                "sha256": "45c56d522276b146a824d76aaa7167d96f8b6a2849e0682246f4b161464e6e9c",
                "urls": _urls("Assets/Avatars/Professions/Business_Male_04/Textures/m015_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Business_Male_04/Business_Male_04.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_business_male_05",
        "source": {
            "path": "Assets/Avatars/Professions/Business_Male_05/Export/Business_Male_05_facial.fbx",
            "sha256": "52b0e9f70fb2954702dae3092b1af51946fb59a4b523b5d265271ff449d21f94",
            "urls": _urls("Assets/Avatars/Professions/Business_Male_05/Export/Business_Male_05_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Business_Male_05/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Business_Male_05/Textures/m016_body_color.tga",
                "sha256": "2c4b2bae2ce46ba75516ee23d4e58e63c75183fde3b9336f079f071d33276a89",
                "urls": _urls("Assets/Avatars/Professions/Business_Male_05/Textures/m016_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Business_Male_05/Textures/m016_head_color.tga",
                "sha256": "fc70452d6916baa122078ffe759a1278b8ae44993b3aa570c250b5d40f0ea666",
                "urls": _urls("Assets/Avatars/Professions/Business_Male_05/Textures/m016_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Business_Male_05/Business_Male_05.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_business_male_06",
        "source": {
            "path": "Assets/Avatars/Professions/Business_Male_06/Export/Business_Male_06_facial.fbx",
            "sha256": "5160c0c5f3cd153081e8caff98ecdf621913f3fa341d4ca892b531338ff5206e",
            "urls": _urls("Assets/Avatars/Professions/Business_Male_06/Export/Business_Male_06_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Business_Male_06/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Business_Male_06/Textures/m025_body_color.tga",
                "sha256": "36abf3edc359181188961d24fa59e7140f32e2f328d1ba7b3d644aa8477b3a22",
                "urls": _urls("Assets/Avatars/Professions/Business_Male_06/Textures/m025_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Business_Male_06/Textures/m025_head_color.tga",
                "sha256": "5f0ab4b879f0bd8834390a2ad6f3c99b6a7821c6293ec1bcb17fa1ba87f0cf39",
                "urls": _urls("Assets/Avatars/Professions/Business_Male_06/Textures/m025_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Business_Male_06/Business_Male_06.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_business_male_07",
        "source": {
            "path": "Assets/Avatars/Professions/Business_Male_07/Export/Business_Male_07_facial.fbx",
            "sha256": "6f6aecd35a509ee3e42a9db31f3f6612ef400d79457297fed0d6a0457c4854e9",
            "urls": _urls("Assets/Avatars/Professions/Business_Male_07/Export/Business_Male_07_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Business_Male_07/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Business_Male_07/Textures/m018_body_color.tga",
                "sha256": "e95d6b706c641e72f45ab02191e8edc1af6b25839ae6362762b39d0958e4cea0",
                "urls": _urls("Assets/Avatars/Professions/Business_Male_07/Textures/m018_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Business_Male_07/Textures/m018_head_color.tga",
                "sha256": "2e25f8fd67c914a5c01ace3768b78584a778344793ac63982b33ac6e86f1eff2",
                "urls": _urls("Assets/Avatars/Professions/Business_Male_07/Textures/m018_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Business_Male_07/Business_Male_07.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_chef_female_01",
        "source": {
            "path": "Assets/Avatars/Professions/Chef_Female_01/Export/Chef_Female_01_facial.fbx",
            "sha256": "e9d8f001ab5018c4426dff387c50d766d6a42da55569c92a57be119f52ae2ff7",
            "urls": _urls("Assets/Avatars/Professions/Chef_Female_01/Export/Chef_Female_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Chef_Female_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Chef_Female_01/Textures/f110_body_color.tga",
                "sha256": "1569cfef7176687409b8fe037110a18a760bdc093b355bd577adc71e7cecd0ab",
                "urls": _urls("Assets/Avatars/Professions/Chef_Female_01/Textures/f110_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Chef_Female_01/Textures/f110_head_color_a.tga",
                "sha256": "92030fb20c5e64469883a41bfcf249a221af48d0e35c1dcc68655a932b478e17",
                "urls": _urls("Assets/Avatars/Professions/Chef_Female_01/Textures/f110_head_color_a.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Chef_Female_01/Chef_Female_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_construction_female_01",
        "source": {
            "path": "Assets/Avatars/Professions/Construction_Female_01/Export/Construction_Female_01_facial.fbx",
            "sha256": "8b3181926036da316bba73d2340a438a7561f709885529c6684261b5a2090206",
            "urls": _urls("Assets/Avatars/Professions/Construction_Female_01/Export/Construction_Female_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Construction_Female_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Construction_Female_01/Textures/f101_body_color.tga",
                "sha256": "1d7cc8b2e04c1664de8243642ffdbb21b97ddc8d004819b13a2bba0123f53145",
                "urls": _urls("Assets/Avatars/Professions/Construction_Female_01/Textures/f101_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Female_01/Textures/f101_head_color.tga",
                "sha256": "2c97fa8deac807f40ddb43b628f5ac6ec6866dc9429d17ade1a54a4323ab2e4a",
                "urls": _urls("Assets/Avatars/Professions/Construction_Female_01/Textures/f101_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Female_01/Textures/f101_helmet_color.tga",
                "sha256": "5b9f70e2cefb06ad4fdc76a5e3e84b35f9c72f07f397100c2ecc7eeccc3ea5b2",
                "urls": _urls("Assets/Avatars/Professions/Construction_Female_01/Textures/f101_helmet_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Construction_Female_01/Construction_Female_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_construction_male_01",
        "source": {
            "path": "Assets/Avatars/Professions/Construction_Male_01/Export/Construction_Male_01_facial.fbx",
            "sha256": "5331813c4e0419429ce71fcad976d59d8aa7b366ea2f7187d2449259b61c1f0d",
            "urls": _urls("Assets/Avatars/Professions/Construction_Male_01/Export/Construction_Male_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Construction_Male_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Construction_Male_01/Textures/m111_body_color.tga",
                "sha256": "e1936c0b0c35e6c9fa2b43734513c0c381627e1ae5c42f9ff7ee361e34a4ed0e",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_01/Textures/m111_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Male_01/Textures/m111_head_color.tga",
                "sha256": "27b3cea6654c2ef31bc8410db9d7dc53ebacf6babf9a49dd91f26cd8e076993e",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_01/Textures/m111_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Male_01/Textures/m111_helmet_color.tga",
                "sha256": "b6c8690a8e110b4f3075282e2fefa2cc6004b7912952f277697c63d114dbbd8d",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_01/Textures/m111_helmet_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Male_01/Textures/m111_opacity_color.tga",
                "sha256": "45a2ffb28682599e8a4424e0b1148eb1996b09c481882b1b0be4877fa7ecf20d",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_01/Textures/m111_opacity_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Male_01/Textures/m111_tools_color.tga",
                "sha256": "a2c99065c0abbc80edd4f509101c003cd1c564c9887b5ec60755c0772d4466e1",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_01/Textures/m111_tools_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Construction_Male_01/Construction_Male_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_construction_male_02",
        "source": {
            "path": "Assets/Avatars/Professions/Construction_Male_02/Export/Construction_Male_02_facial.fbx",
            "sha256": "714656cf62797d1185cb8184eed7218c0aaca997fc8dd8398757a20879e4eeb9",
            "urls": _urls("Assets/Avatars/Professions/Construction_Male_02/Export/Construction_Male_02_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Construction_Male_02/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Construction_Male_02/Textures/m101_body_color.tga",
                "sha256": "193f8332af1c4b5a2fd5de8d811c76cd35ab77c28ffb38910366f85f1ff8227c",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_02/Textures/m101_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Male_02/Textures/m101_head_color.tga",
                "sha256": "e78198aaa2f4ce94e4ac884947e0775ad5dec913601997525ca573f1fc9cfed5",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_02/Textures/m101_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Male_02/Textures/m101_helmet_color.tga",
                "sha256": "5b9f70e2cefb06ad4fdc76a5e3e84b35f9c72f07f397100c2ecc7eeccc3ea5b2",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_02/Textures/m101_helmet_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Construction_Male_02/Construction_Male_02.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_construction_male_03",
        "source": {
            "path": "Assets/Avatars/Professions/Construction_Male_03/Export/Construction_Male_03_facial.fbx",
            "sha256": "3e8ccffe1c8c6a8d4b2f5871a3186a23007076711eeb541ffec45fc0c5902c96",
            "urls": _urls("Assets/Avatars/Professions/Construction_Male_03/Export/Construction_Male_03_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Construction_Male_03/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Construction_Male_03/Textures/m102_body_color.tga",
                "sha256": "b12140e2779ead0a02bae99e6aa8eb0cd380286800f92e3c7acb73200f046189",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_03/Textures/m102_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Male_03/Textures/m102_head_color.tga",
                "sha256": "243f0cf421a8c8f150284d50a4095f8f5e9ac7f4097b538f22d2fe40b030f696",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_03/Textures/m102_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Male_03/Textures/m102_helmet_color.tga",
                "sha256": "5b9f70e2cefb06ad4fdc76a5e3e84b35f9c72f07f397100c2ecc7eeccc3ea5b2",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_03/Textures/m102_helmet_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Male_03/Textures/m102_tools_color.tga",
                "sha256": "a2c99065c0abbc80edd4f509101c003cd1c564c9887b5ec60755c0772d4466e1",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_03/Textures/m102_tools_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Construction_Male_03/Construction_Male_03.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_construction_male_04",
        "source": {
            "path": "Assets/Avatars/Professions/Construction_Male_04/Export/Construction_Male_04_facial.fbx",
            "sha256": "f5dea5a730021b0ab66788913bcb645743b5bfe3d0e7c8317d640bf2f7c9f479",
            "urls": _urls("Assets/Avatars/Professions/Construction_Male_04/Export/Construction_Male_04_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Construction_Male_04/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Construction_Male_04/Textures/m103_body_color.tga",
                "sha256": "80e27cd65c5f4f81becbb47221c6a7ca82e29e3ac69b361fa188bb824d29e7c4",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_04/Textures/m103_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Male_04/Textures/m103_head_color.tga",
                "sha256": "159faae75fa8bbb31831718c55f327423e82f32f6799cf482d9e6193e686151f",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_04/Textures/m103_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Male_04/Textures/m103_helmet_color.tga",
                "sha256": "5b9f70e2cefb06ad4fdc76a5e3e84b35f9c72f07f397100c2ecc7eeccc3ea5b2",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_04/Textures/m103_helmet_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Male_04/Textures/m103_tools_color.tga",
                "sha256": "a2c99065c0abbc80edd4f509101c003cd1c564c9887b5ec60755c0772d4466e1",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_04/Textures/m103_tools_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Construction_Male_04/Construction_Male_04.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_construction_male_05",
        "source": {
            "path": "Assets/Avatars/Professions/Construction_Male_05/Export/Construction_Male_05_facial.fbx",
            "sha256": "bfeaec4663a64ce836f439c93ca177fb4e1cbfaebe972a545464198b0636ca8c",
            "urls": _urls("Assets/Avatars/Professions/Construction_Male_05/Export/Construction_Male_05_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Construction_Male_05/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Construction_Male_05/Textures/m104_body_color.tga",
                "sha256": "5f3fd75aa79a0f985f36b311aed779f74e06b4c331161427390170b2b6d9233e",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_05/Textures/m104_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Male_05/Textures/m104_head_color.tga",
                "sha256": "9fe8fb0c1f21dfc333f5749bef421290fc9c8d9072438d4e3905955096fd18a0",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_05/Textures/m104_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Male_05/Textures/m104_helmet_color.tga",
                "sha256": "5b9f70e2cefb06ad4fdc76a5e3e84b35f9c72f07f397100c2ecc7eeccc3ea5b2",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_05/Textures/m104_helmet_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Construction_Male_05/Construction_Male_05.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_construction_male_06",
        "source": {
            "path": "Assets/Avatars/Professions/Construction_Male_06/Export/Construction_Male_06_facial.fbx",
            "sha256": "8d74fd77e3a84ace3d160f319f758eba7854858f7f7ebc39778f8ebc46e2a3c4",
            "urls": _urls("Assets/Avatars/Professions/Construction_Male_06/Export/Construction_Male_06_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Construction_Male_06/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Construction_Male_06/Textures/m105_body_color.tga",
                "sha256": "aabc3b8184f2363e1a80b6b0b92df78e4165c92c267ad6dd5596144b31e96d0b",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_06/Textures/m105_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Male_06/Textures/m105_head_color.tga",
                "sha256": "229c2a784c9dc160edfc570d7d0d29deed4702e2f3a0163770b79571280f85d2",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_06/Textures/m105_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Male_06/Textures/m105_helmet_color.tga",
                "sha256": "5b9f70e2cefb06ad4fdc76a5e3e84b35f9c72f07f397100c2ecc7eeccc3ea5b2",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_06/Textures/m105_helmet_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Male_06/Textures/m105_tools_color.tga",
                "sha256": "a2c99065c0abbc80edd4f509101c003cd1c564c9887b5ec60755c0772d4466e1",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_06/Textures/m105_tools_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Construction_Male_06/Construction_Male_06.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_construction_male_07",
        "source": {
            "path": "Assets/Avatars/Professions/Construction_Male_07/Export/Construction_Male_07_facial.fbx",
            "sha256": "cdf7ce4caf44e72aa9d9216e4d0f9d37c35e31e73b02377543f5104c638d375e",
            "urls": _urls("Assets/Avatars/Professions/Construction_Male_07/Export/Construction_Male_07_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Construction_Male_07/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Construction_Male_07/Textures/m107_body_color.tga",
                "sha256": "8472cafe735a8b3f495dcd1021a92f0468ea720d7cfce86cdd85911ed1fed565",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_07/Textures/m107_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Male_07/Textures/m107_head_color.tga",
                "sha256": "d143f1cfef994f440840564cc4955e5f17a1c7a40d15f9cb0f5a20f358da9075",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_07/Textures/m107_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Male_07/Textures/m107_helmet_color.tga",
                "sha256": "5177905cdddefd5fe0729b0b7d3b8bf187b5d7c1d278bbf83c130070148436c0",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_07/Textures/m107_helmet_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Construction_Male_07/Construction_Male_07.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_construction_male_08",
        "source": {
            "path": "Assets/Avatars/Professions/Construction_Male_08/Export/Construction_Male_08_facial.fbx",
            "sha256": "d2e2320b7abb3c7a5564e36ea4036c664c642f2bae27b85d61fc91658dee848d",
            "urls": _urls("Assets/Avatars/Professions/Construction_Male_08/Export/Construction_Male_08_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Construction_Male_08/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Construction_Male_08/Textures/m108_body_color.tga",
                "sha256": "1d7cc8b2e04c1664de8243642ffdbb21b97ddc8d004819b13a2bba0123f53145",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_08/Textures/m108_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Male_08/Textures/m108_head_color.tga",
                "sha256": "828e8922f487dcb20ef366cf4a90c749d41033b87bcd232154993a0c88a5db1e",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_08/Textures/m108_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Construction_Male_08/Textures/m108_helmet_color.tga",
                "sha256": "5b9f70e2cefb06ad4fdc76a5e3e84b35f9c72f07f397100c2ecc7eeccc3ea5b2",
                "urls": _urls("Assets/Avatars/Professions/Construction_Male_08/Textures/m108_helmet_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Construction_Male_08/Construction_Male_08.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_delivery_male_01",
        "source": {
            "path": "Assets/Avatars/Professions/Delivery_Male_01/Export/Delivery_Male_01_facial.fbx",
            "sha256": "0fd3a0d51bcbf53e1cfb50ceb82ba708ae0728501613b3b33679e53723b5dd5b",
            "urls": _urls("Assets/Avatars/Professions/Delivery_Male_01/Export/Delivery_Male_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Delivery_Male_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Delivery_Male_01/Textures/m112_body_color.tga",
                "sha256": "11a38aea3b9298570f534c4c496f5db7ecfbbcec158f844bfb2c194ebc6d632e",
                "urls": _urls("Assets/Avatars/Professions/Delivery_Male_01/Textures/m112_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Delivery_Male_01/Textures/m112_head_color.tga",
                "sha256": "b71fec9a9ed3afde8002b5f101056f52a93982ee733e2573b8041fd8f28bb1d8",
                "urls": _urls("Assets/Avatars/Professions/Delivery_Male_01/Textures/m112_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Delivery_Male_01/Delivery_Male_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_female_adult_01",
        "source": {
            "path": "Assets/Avatars/Adults/Female_Adult_01/Export/Female_Adult_01_facial.fbx",
            "sha256": "2e6ba71fb83a6899e3d4dd35da07fb5b078eef0c4d593f73d70cfc05dc4644cb",
            "urls": _urls("Assets/Avatars/Adults/Female_Adult_01/Export/Female_Adult_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Female_Adult_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Female_Adult_01/Textures/f001_body_color.tga",
                "sha256": "c038b01c5d05831c3f4e8c6daa18394e8a4851372acd3fcbdf30e7ee53c56cae",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_01/Textures/f001_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_01/Textures/f001_head_color.tga",
                "sha256": "0d3153c59c54908d5f5194ffe3a7d882351f0dd74f9ef44ab3a2f164a3bf9d8e",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_01/Textures/f001_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_01/Textures/f001_opacity_color.tga",
                "sha256": "12c9c366814e665687fe64056421213686b50a972a5ad47295f247d6a8ff7369",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_01/Textures/f001_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Adult_01/Female_Adult_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_female_adult_02",
        "source": {
            "path": "Assets/Avatars/Adults/Female_Adult_02/Export/Female_Adult_02_facial.fbx",
            "sha256": "befeeba2248dcb59e5a2875301b0192c8beaa1f14051a642840cfce9c9cdb053",
            "urls": _urls("Assets/Avatars/Adults/Female_Adult_02/Export/Female_Adult_02_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Female_Adult_02/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Female_Adult_02/Textures/f002_body_color.tga",
                "sha256": "94577d184374270beef531394253c864483b9b9cb2c58e30ecd9364e8baa9f29",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_02/Textures/f002_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_02/Textures/f002_head_color.tga",
                "sha256": "a258f150c9a185d0335b74bd16acb8f4c18eabf469e2e2ea97066e20aa475a66",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_02/Textures/f002_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_02/Textures/f002_opacity_color.tga",
                "sha256": "6f6bde560371ac39cd65f8f1f26e0e7db8b8c7d6224c4139844a21593c962d45",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_02/Textures/f002_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Adult_02/Female_Adult_02.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_female_adult_03",
        "source": {
            "path": "Assets/Avatars/Adults/Female_Adult_03/Export/Female_Adult_03_facial.fbx",
            "sha256": "918c3de818a49b58d21e6106ffe8622c5fe84e518f2fd172a36db2fe89146901",
            "urls": _urls("Assets/Avatars/Adults/Female_Adult_03/Export/Female_Adult_03_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Female_Adult_03/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Female_Adult_03/Textures/f003_body_color.tga",
                "sha256": "fc22fd6bd6686d5638bab7d24cdb435d180e6065325796b41b1966f047843e2c",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_03/Textures/f003_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_03/Textures/f003_head_color.tga",
                "sha256": "4c45609d3385a5358378424f72615637e061ff56c66343a71045adc04b7a27df",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_03/Textures/f003_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_03/Textures/f003_opacity_color.tga",
                "sha256": "31c5ae34c355c71aef8ec8c67ece37009f385a1081db378df5e7987158aec523",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_03/Textures/f003_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Adult_03/Female_Adult_03.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_female_adult_04",
        "source": {
            "path": "Assets/Avatars/Adults/Female_Adult_04/Export/Female_Adult_04_facial.fbx",
            "sha256": "ce83b428828314ef675d1a64ca17d8c3d2178cc4f8b3e80273483f83f08748fb",
            "urls": _urls("Assets/Avatars/Adults/Female_Adult_04/Export/Female_Adult_04_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Female_Adult_04/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Female_Adult_04/Textures/f004_body_color.tga",
                "sha256": "02c1362ed7daed6cb3aac33dc85f8e635c9be29265c7d96515c8ca7230c50781",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_04/Textures/f004_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_04/Textures/f004_head_color.tga",
                "sha256": "61b418a825e85514541f28c5968e9e0a0d1897506f7c7bccd27eef336e1473ef",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_04/Textures/f004_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_04/Textures/f004_opacity_color.tga",
                "sha256": "cf9b868f3f2b9f48ee3d764d1b8f611df94167e393f6275c04779963b3ddd506",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_04/Textures/f004_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Adult_04/Female_Adult_04.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_female_adult_05",
        "source": {
            "path": "Assets/Avatars/Adults/Female_Adult_05/Export/Female_Adult_05_facial.fbx",
            "sha256": "8fdc024d3a1088839712b9ea2510322d3e9b03e2f20b9f9554e4c7cb30f58d16",
            "urls": _urls("Assets/Avatars/Adults/Female_Adult_05/Export/Female_Adult_05_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Female_Adult_05/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Female_Adult_05/Textures/f005_body_color.tga",
                "sha256": "e15c1c5c0a7fca62be865c426c69ecad703da904d2456d040bbba73cedae8e81",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_05/Textures/f005_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_05/Textures/f005_head_color.tga",
                "sha256": "4e3be559aab4a52d5b55c65447daa8922e633cac049361386a185753d072f1e6",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_05/Textures/f005_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_05/Textures/f005_opacity_color.tga",
                "sha256": "8573246d70931d4a2b0fc330024c2b3df4f450de368b4eedd21bb3276855d456",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_05/Textures/f005_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Adult_05/Female_Adult_05.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_female_adult_06",
        "source": {
            "path": "Assets/Avatars/Adults/Female_Adult_06/Export/Female_Adult_06_facial.fbx",
            "sha256": "b91c6e50deea83521f71f1d75b08bd1b34ef81d9b5ca4daf71a40ed64cf2ae90",
            "urls": _urls("Assets/Avatars/Adults/Female_Adult_06/Export/Female_Adult_06_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Female_Adult_06/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Female_Adult_06/Textures/f202_body_color.tga",
                "sha256": "df4f7dfa0dd1b7fea8ec723be18d00cbb511698a933a05add9d219860e71e51f",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_06/Textures/f202_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_06/Textures/f202_head_color.tga",
                "sha256": "1b625b6c5a3861c72284fe03707a27bca50ded1c33d0b563b867aad9aaf5d828",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_06/Textures/f202_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_06/Textures/f202_opacity_color.tga",
                "sha256": "8c7268f2057365ebd3b318e9e2802871185ee7e44b5ff401d4ce8a14f0cebf70",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_06/Textures/f202_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Adult_06/Female_Adult_06.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_female_adult_07",
        "source": {
            "path": "Assets/Avatars/Adults/Female_Adult_07/Export/Female_Adult_07_facial.fbx",
            "sha256": "88b359300657ea0efdbb34de7ab804db8b43c58b2dc143c62ed2615e75936fbc",
            "urls": _urls("Assets/Avatars/Adults/Female_Adult_07/Export/Female_Adult_07_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Female_Adult_07/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Female_Adult_07/Textures/f007_body_color.tga",
                "sha256": "9a2e740bce46ff2e00c8a24074ee28a1d63198024d03718d5fde6cbfe7ef0fd3",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_07/Textures/f007_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_07/Textures/f007_head_color.tga",
                "sha256": "65e399a091d27b2e66f202ba3628c270f513f80a1ea5776771f5e9239ddeed15",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_07/Textures/f007_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_07/Textures/f007_opacity_color.tga",
                "sha256": "c7c59dfb5f79160ac7cb88091b7c3e9148f9868008915f35ebfe29dc34e917c1",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_07/Textures/f007_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Adult_07/Female_Adult_07.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_female_adult_08",
        "source": {
            "path": "Assets/Avatars/Adults/Female_Adult_08/Export/Female_Adult_08_facial.fbx",
            "sha256": "a98436064305b968d8bbf8a84632c746dbf5674c572f1916264f13ce53e7422d",
            "urls": _urls("Assets/Avatars/Adults/Female_Adult_08/Export/Female_Adult_08_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Female_Adult_08/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Female_Adult_08/Textures/f008_body_color.tga",
                "sha256": "13fad57cdcfaee92264172ef076539d928bbc1ba86309f493cd7dae06137d4fa",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_08/Textures/f008_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_08/Textures/f008_head_color.tga",
                "sha256": "17e73fd0e0fb4e769b2a29c85922bad356a55d1fa0d4628c906ead0403793d35",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_08/Textures/f008_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_08/Textures/f008_opacity_color.tga",
                "sha256": "9d2fdbbf9df2ecbb34082541c82bf1d464fbddc3b5f8683d0ea060a667cdeb8e",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_08/Textures/f008_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Adult_08/Female_Adult_08.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_female_adult_09",
        "source": {
            "path": "Assets/Avatars/Adults/Female_Adult_09/Export/Female_Adult_09_facial.fbx",
            "sha256": "4378899297e2acde9b331e6e55f83acff70ae5c26c86438231fb83770831f04a",
            "urls": _urls("Assets/Avatars/Adults/Female_Adult_09/Export/Female_Adult_09_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Female_Adult_09/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Female_Adult_09/Textures/f009_body_color.tga",
                "sha256": "7e2a7688798489cb2a124947c581c1f5c0cd62b36303d5cee1d9b0baf320724b",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_09/Textures/f009_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_09/Textures/f009_head_color.tga",
                "sha256": "b311e6f30a9b587d62e4fd301354b24ea7f58a6cdf2c39abb73d46d9d40e799a",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_09/Textures/f009_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_09/Textures/f009_opacity_color.tga",
                "sha256": "868688524e4427758e716da5cc9bc3a6c6b35cf640e4fbe81c99618a750babf4",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_09/Textures/f009_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Adult_09/Female_Adult_09.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_female_adult_10",
        "source": {
            "path": "Assets/Avatars/Adults/Female_Adult_10/Export/Female_Adult_10_facial.fbx",
            "sha256": "7b7208b23688af2f884570a4aaa47ef803442fba2bdb2433f196bb977459e4b5",
            "urls": _urls("Assets/Avatars/Adults/Female_Adult_10/Export/Female_Adult_10_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Female_Adult_10/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Female_Adult_10/Textures/f201_body_color.tga",
                "sha256": "5cdeb94f6f8958298a7225280bb89c0cff30115a7199c3385dca0478c6d3ab5c",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_10/Textures/f201_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_10/Textures/f201_head_color.tga",
                "sha256": "a35402c2a3c7155b57f26724b5ca61bdde2d6ae05a7a7ef5aa782eb83d1fc90a",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_10/Textures/f201_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_10/Textures/f201_opacity_color.tga",
                "sha256": "104110df808e2ba9d0667c961bd262e2d1c29773577b98c9bb2720b3e22a89c9",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_10/Textures/f201_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Adult_10/Female_Adult_10.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_female_adult_11",
        "source": {
            "path": "Assets/Avatars/Adults/Female_Adult_11/Export/Female_Adult_11_facial.fbx",
            "sha256": "7ddb77aedb39fa1dd17dc3b5beffaf260769f39cbace52e9e6cc62cd93ee1af9",
            "urls": _urls("Assets/Avatars/Adults/Female_Adult_11/Export/Female_Adult_11_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Female_Adult_11/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Female_Adult_11/Textures/f011_body_color.tga",
                "sha256": "e9797c77c32009ba0485aa351876063daa0e88250fba4884377faf8cea1d5eb6",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_11/Textures/f011_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_11/Textures/f011_head_color.tga",
                "sha256": "f2439ebb800708c467f3cf0147568d3e9c3c61ac76977363fc992d16e8b38efe",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_11/Textures/f011_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_11/Textures/f011_opacity_color.tga",
                "sha256": "07d5e246c49b95a15c336e4135d1d9a5cebfe2e3cb68b6041346ddf8c61b12f0",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_11/Textures/f011_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Adult_11/Female_Adult_11.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_female_adult_12",
        "source": {
            "path": "Assets/Avatars/Adults/Female_Adult_12/Export/Female_Adult_12_facial.fbx",
            "sha256": "0dd67a4fd3f9d9b3a73d17e0862742ebb3197016387915b41f4815d50308c7ef",
            "urls": _urls("Assets/Avatars/Adults/Female_Adult_12/Export/Female_Adult_12_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Female_Adult_12/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Female_Adult_12/Textures/f012_body_color.tga",
                "sha256": "7f517e4c12738bda2638786f8d6557920e3481a80a9b34d7af4f1c2f30e20dca",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_12/Textures/f012_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_12/Textures/f012_head_color.tga",
                "sha256": "1ae65738cd3660055236357a525c3dc8edda56e64a5275f5a083e8c7c356d941",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_12/Textures/f012_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_12/Textures/f012_opacity_color.tga",
                "sha256": "6a8ef2b5554b504a298a17856de12bdee7fee5a87265726ee0b373f0752a95c7",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_12/Textures/f012_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Adult_12/Female_Adult_12.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_female_adult_14",
        "source": {
            "path": "Assets/Avatars/Adults/Female_Adult_14/Export/Female_Adult_14_facial.fbx",
            "sha256": "8fcaa34c4ed5c3ea5f6b9add7e9a39ac0184d11232688102ef0811ef8cf2914c",
            "urls": _urls("Assets/Avatars/Adults/Female_Adult_14/Export/Female_Adult_14_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Female_Adult_14/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Female_Adult_14/Textures/f017_body_color.tga",
                "sha256": "feed2c59b6c4eb2f673cd37d92392686867b4507adf4862c2c3e579f0df51b94",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_14/Textures/f017_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_14/Textures/f017_head_color.tga",
                "sha256": "c5805bb8b3a1c1ddae011696ee742747c9efefa4be5db4a059251c452031023a",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_14/Textures/f017_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_14/Textures/f017_opacity_color.tga",
                "sha256": "2d72503c645408d279d691e2545eddb446b82db57a7519f537bb8fe33fde26aa",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_14/Textures/f017_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Adult_14/Female_Adult_14.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_female_adult_15",
        "source": {
            "path": "Assets/Avatars/Adults/Female_Adult_15/Export/Female_Adult_15_facial.fbx",
            "sha256": "aad9bf0fdbbd68ecd0bb692e0d79bab05fef6932d6e8ae27349c78fd49986a81",
            "urls": _urls("Assets/Avatars/Adults/Female_Adult_15/Export/Female_Adult_15_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Female_Adult_15/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Female_Adult_15/Textures/f018_body_color.tga",
                "sha256": "d3e41b8a2845b2dd546c2ffb166b18541bf2937b8a336d6cadf4d4c725047df5",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_15/Textures/f018_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_15/Textures/f018_head_color.tga",
                "sha256": "48fef42795a7bc800c305de504126f079925f297ff19e0ed377eff2668eb81f8",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_15/Textures/f018_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_15/Textures/f018_opacity_color.tga",
                "sha256": "879270fb466c3f2e264d45ac6c6c694b94bb58e94cfb035721567b04109546f2",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_15/Textures/f018_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Adult_15/Female_Adult_15.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_female_adult_16",
        "source": {
            "path": "Assets/Avatars/Adults/Female_Adult_16/Export/Female_Adult_16_facial.fbx",
            "sha256": "d4b749904ded0abcb38e9eaa89003c90ba8073ce57b2999592c5e6ba87dd5cb5",
            "urls": _urls("Assets/Avatars/Adults/Female_Adult_16/Export/Female_Adult_16_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Female_Adult_16/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Female_Adult_16/Textures/f204_color.tga",
                "sha256": "06d523c133ee40a791fdb5b637bd35796ab782ed91028a2d8f03cb3bd10ede51",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_16/Textures/f204_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Adult_16/Female_Adult_16.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_female_adult_17",
        "source": {
            "path": "Assets/Avatars/Adults/Female_Adult_17/Export/Female_Adult_17_facial.fbx",
            "sha256": "9d17d5b7d9dc32f5e975ab8d8cd269cc5469cfd95c2f34305c5df3259ed0a8de",
            "urls": _urls("Assets/Avatars/Adults/Female_Adult_17/Export/Female_Adult_17_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Female_Adult_17/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Female_Adult_17/Textures/f006_body_color.tga",
                "sha256": "d657c9113b23c72a58bca56bcfe7c0956caea976a6144c3f53c0181b9f2b746d",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_17/Textures/f006_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_17/Textures/f006_head_color.tga",
                "sha256": "f23bfa861e036dc9a39ae8c6595bf0128f021eb762464e58f72907a9b49ecbfa",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_17/Textures/f006_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_17/Textures/f006_opacity_color.tga",
                "sha256": "2ce67c662cf20256c8bf0713e4aeff5f7be0ae3cee981df119dbc7d32111e3d0",
                "urls": _urls("Assets/Avatars/Adults/Female_Adult_17/Textures/f006_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Adult_17/Female_Adult_17.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_female_child_01",
        "source": {
            "path": "Assets/Avatars/Children/Female_Child_01/Export/Female_Child_01_facial.fbx",
            "sha256": "a27a43a343ca11757e1b64fda2259c74312bbf0cf61a1ffa60ad94acb7463fad",
            "urls": _urls("Assets/Avatars/Children/Female_Child_01/Export/Female_Child_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Female_Child_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Children/Female_Child_01/Textures/cf001_body_color.tga",
                "sha256": "73f5ac2b47c1dd09a60f87bf52fce297ae82476965ee1dd56a24ebc0e5be9349",
                "urls": _urls("Assets/Avatars/Children/Female_Child_01/Textures/cf001_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Children/Female_Child_01/Textures/cf001_head_color.tga",
                "sha256": "288227a3af5195b36e54af293787534b4f70cfb0a24589430b3376c12f93e377",
                "urls": _urls("Assets/Avatars/Children/Female_Child_01/Textures/cf001_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Child_01/Female_Child_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_female_child_02",
        "source": {
            "path": "Assets/Avatars/Children/Female_Child_02/Export/Female_Child_02_facial.fbx",
            "sha256": "be8fd69f283c99a42322b813de125d502e6bdf27095cab2c55787c793a635c67",
            "urls": _urls("Assets/Avatars/Children/Female_Child_02/Export/Female_Child_02_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Female_Child_02/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Children/Female_Child_02/Textures/cf011_body_color.tga",
                "sha256": "0982ad0db8b00ea18a075017c7554617d77f860c56f4b591236c6fde38d1346e",
                "urls": _urls("Assets/Avatars/Children/Female_Child_02/Textures/cf011_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Children/Female_Child_02/Textures/cf011_head_color.tga",
                "sha256": "217720e98e08ec83881fcc5b4ed9c45110c512d922bd85590236269629de8943",
                "urls": _urls("Assets/Avatars/Children/Female_Child_02/Textures/cf011_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Child_02/Female_Child_02.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_female_party_01",
        "source": {
            "path": "Assets/Avatars/Adults/Female_Party_01/Export/Female_Party_01_facial.fbx",
            "sha256": "da8c320f515e3cfb025ed3a011a5fcbb8ab4d0fa651f2449f7e9e20f83d439c1",
            "urls": _urls("Assets/Avatars/Adults/Female_Party_01/Export/Female_Party_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Female_Party_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Female_Party_01/Textures/f010_body_color.tga",
                "sha256": "0edf3ed49427433e6a5d50c2016b099f5136202a234ab3a1dbb9bed564ea836b",
                "urls": _urls("Assets/Avatars/Adults/Female_Party_01/Textures/f010_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Party_01/Textures/f010_head_color.tga",
                "sha256": "b35fa5c29ce12f156d2a6755d312a2635853ef821a5d21fa8e66d1fe2418e132",
                "urls": _urls("Assets/Avatars/Adults/Female_Party_01/Textures/f010_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Party_01/Textures/f010_opacity_color.tga",
                "sha256": "8b32dbe28c4f80a59f992e18af5d45b26e3627131370651aa94062a01e9bb984",
                "urls": _urls("Assets/Avatars/Adults/Female_Party_01/Textures/f010_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Party_01/Female_Party_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_female_party_02",
        "source": {
            "path": "Assets/Avatars/Adults/Female_Party_02/Export/Female_Party_02_facial.fbx",
            "sha256": "f4fa6b2287b61c55fbe47d57c762cd26323de42825ba8b5e008f7efdfa4d6e3a",
            "urls": _urls("Assets/Avatars/Adults/Female_Party_02/Export/Female_Party_02_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Female_Party_02/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Female_Party_02/Textures/f022_body_color.tga",
                "sha256": "04c895f50ea3129f8eb96163b3e136a6f2014d38d5c0194607d898c8aaf69121",
                "urls": _urls("Assets/Avatars/Adults/Female_Party_02/Textures/f022_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Party_02/Textures/f022_head_color.tga",
                "sha256": "223acc647b67d74b23a1736727703acffe15a038c95ccd2843999639993c44e6",
                "urls": _urls("Assets/Avatars/Adults/Female_Party_02/Textures/f022_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Party_02/Textures/f022_opacity_color.tga",
                "sha256": "9ef9f2e4612be753d65290e8a7388cad8c792b0fcb8c4f1c24c4297aa2ee448b",
                "urls": _urls("Assets/Avatars/Adults/Female_Party_02/Textures/f022_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Party_02/Female_Party_02.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_fire_female_01",
        "source": {
            "path": "Assets/Avatars/Professions/Fire_Female_01/Export/Fire_Female_01_facial.fbx",
            "sha256": "433a535f0e0610baafc0710828c17ff42310d0f0fe9c682211b48fe5daba961a",
            "urls": _urls("Assets/Avatars/Professions/Fire_Female_01/Export/Fire_Female_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Fire_Female_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Fire_Female_01/Textures/m131_body_color.tga",
                "sha256": "8d76f0cbd9c2f4212e4c04c5f778c2cc1b851ebb92b66a42ab04d6e92275ebe5",
                "urls": _urls("Assets/Avatars/Professions/Fire_Female_01/Textures/m131_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Female_01/Textures/m131_flashlight_color.tga",
                "sha256": "7d4c6bf8185aca8c3f9e6b82dee30e69a1515a25651890cec8ecf5dee00f49f1",
                "urls": _urls("Assets/Avatars/Professions/Fire_Female_01/Textures/m131_flashlight_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Female_01/Textures/m131_head_color.tga",
                "sha256": "b9664abed1010a2bb8863f89d2419dbf69929ee5dcd9ab4332aaa93fa0ef80da",
                "urls": _urls("Assets/Avatars/Professions/Fire_Female_01/Textures/m131_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Female_01/Textures/m131_helmet_color.tga",
                "sha256": "78527f3e7a4b26e0cababccd82e764a212f864a3814cb5245c76f769aa44b842",
                "urls": _urls("Assets/Avatars/Professions/Fire_Female_01/Textures/m131_helmet_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Female_01/Textures/m131_mask_color.tga",
                "sha256": "208cbc79b4b8883702befcad91167b6f037d13eeae63ecbbd76ecb53f88cddec",
                "urls": _urls("Assets/Avatars/Professions/Fire_Female_01/Textures/m131_mask_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Female_01/Textures/m131_opacity_color.tga",
                "sha256": "75aafc6e11f4484ffe24489a3379654fe98d50e5925fdd0531615c197a8d7f5d",
                "urls": _urls("Assets/Avatars/Professions/Fire_Female_01/Textures/m131_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Fire_Female_01/Fire_Female_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_fire_female_02",
        "source": {
            "path": "Assets/Avatars/Professions/Fire_Female_02/Export/Fire_Female_02_facial.fbx",
            "sha256": "debce289d40ea80a5684bd99ba62ba0d45ae3ac55a0a12f9e77ed817b67a1242",
            "urls": _urls("Assets/Avatars/Professions/Fire_Female_02/Export/Fire_Female_02_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Fire_Female_02/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Fire_Female_02/Textures/m133_body_color.tga",
                "sha256": "7544b11439ef7d609a97fb80659a4adba84f6ce05b06d4e61d37e623faa8d304",
                "urls": _urls("Assets/Avatars/Professions/Fire_Female_02/Textures/m133_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Female_02/Textures/m133_flashlight_color.tga",
                "sha256": "ce7c852a4b667d85827f2d29833238b4c5b88f42a182aa390c39cdc966dae7b4",
                "urls": _urls("Assets/Avatars/Professions/Fire_Female_02/Textures/m133_flashlight_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Female_02/Textures/m133_head_color.tga",
                "sha256": "434a23e9629ec842ce7cdaf26e1cd3d453de101b130309391df21a165ee4739d",
                "urls": _urls("Assets/Avatars/Professions/Fire_Female_02/Textures/m133_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Female_02/Textures/m133_helmet_color.tga",
                "sha256": "8ff1b002b77296db48eb5b73417ceaa97cee8960ccb06e4a5a42287526fdb617",
                "urls": _urls("Assets/Avatars/Professions/Fire_Female_02/Textures/m133_helmet_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Female_02/Textures/m133_mask_color.tga",
                "sha256": "208cbc79b4b8883702befcad91167b6f037d13eeae63ecbbd76ecb53f88cddec",
                "urls": _urls("Assets/Avatars/Professions/Fire_Female_02/Textures/m133_mask_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Female_02/Textures/m133_opacity_color.tga",
                "sha256": "0062b5f119f8018eed395057f997813d49843e343453a76e8182356fb101ced9",
                "urls": _urls("Assets/Avatars/Professions/Fire_Female_02/Textures/m133_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Fire_Female_02/Fire_Female_02.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_fire_female_03",
        "source": {
            "path": "Assets/Avatars/Professions/Fire_Female_03/Export/Fire_Female_03_facial.fbx",
            "sha256": "368229f0d75e1ce5cbf8368795a67ff7e78036986ad091496aa77a42e4024424",
            "urls": _urls("Assets/Avatars/Professions/Fire_Female_03/Export/Fire_Female_03_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Fire_Female_03/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Fire_Female_03/Textures/m137_body_color.tga",
                "sha256": "e04c0f4beeabd3bd94500ebe9e686c9ee862d8641f2dc481ffbcf756d14cdfb5",
                "urls": _urls("Assets/Avatars/Professions/Fire_Female_03/Textures/m137_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Female_03/Textures/m137_flashlight_color.tga",
                "sha256": "f78efcc335e75cd8dd15e5933c171737d8d9371755355371cda659733f3e3b16",
                "urls": _urls("Assets/Avatars/Professions/Fire_Female_03/Textures/m137_flashlight_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Female_03/Textures/m137_head_color.tga",
                "sha256": "c79bcde065bd8d4695dc65c8761d8c5dfb81cb8ed386e202c5dde67e78701b1b",
                "urls": _urls("Assets/Avatars/Professions/Fire_Female_03/Textures/m137_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Female_03/Textures/m137_helmet_color.tga",
                "sha256": "b470534190dc54ce2532995383764910ddd57c5652b728517d5f16e430f57ca7",
                "urls": _urls("Assets/Avatars/Professions/Fire_Female_03/Textures/m137_helmet_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Female_03/Textures/m137_mask_color.tga",
                "sha256": "a906c6f89ca3029da369799dfa06abbcaf736516367dec943dbf9d0db28da00e",
                "urls": _urls("Assets/Avatars/Professions/Fire_Female_03/Textures/m137_mask_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Female_03/Textures/m137_opacity_color.tga",
                "sha256": "ea50ce84a4faa51f1d25301076da91174b1dbcb02e165a5931b9fb8fffd6ee15",
                "urls": _urls("Assets/Avatars/Professions/Fire_Female_03/Textures/m137_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Fire_Female_03/Fire_Female_03.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_fire_male_01",
        "source": {
            "path": "Assets/Avatars/Professions/Fire_Male_01/Export/Fire_Male_01_facial.fbx",
            "sha256": "c0fddc8d6f1899fc6aaa7a4b9676979f245bd57bef551d6fe8fc14684146c8c6",
            "urls": _urls("Assets/Avatars/Professions/Fire_Male_01/Export/Fire_Male_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Fire_Male_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Fire_Male_01/Textures/m138_body_color.tga",
                "sha256": "63dc3bcd5e52e013bb6ac65ee153cbb06354a0632cec49deafcea8190ffcc3e8",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_01/Textures/m138_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_01/Textures/m138_head_color.tga",
                "sha256": "f5fd268e30938b5be79459079f007ee7062354cbb924213e3a7696d79d30d40e",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_01/Textures/m138_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_01/Textures/m138_helmet_color.tga",
                "sha256": "576503ea1401175496c0e09f35973124171b0c3650148ec588bb7fc447a103bf",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_01/Textures/m138_helmet_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Fire_Male_01/Fire_Male_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_fire_male_02",
        "source": {
            "path": "Assets/Avatars/Professions/Fire_Male_02/Export/Fire_Male_02_facial.fbx",
            "sha256": "8fb7ddffab544693a34405f467345f77706cd9437e0a066f355224b9922f5345",
            "urls": _urls("Assets/Avatars/Professions/Fire_Male_02/Export/Fire_Male_02_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Fire_Male_02/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Fire_Male_02/Textures/m132_body_color.tga",
                "sha256": "990b989e9a1aa2da8f82733d0c24642b54bb74e3402365ceed90238d73472a2b",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_02/Textures/m132_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_02/Textures/m132_head_color.tga",
                "sha256": "434a23e9629ec842ce7cdaf26e1cd3d453de101b130309391df21a165ee4739d",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_02/Textures/m132_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_02/Textures/m132_helmet_color.tga",
                "sha256": "8ff1b002b77296db48eb5b73417ceaa97cee8960ccb06e4a5a42287526fdb617",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_02/Textures/m132_helmet_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_02/Textures/m132_opacity_color.tga",
                "sha256": "b273ca7ebaa25aeef22707dfbcc69d8bd405a03088a291f483a245701890a8ee",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_02/Textures/m132_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Fire_Male_02/Fire_Male_02.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_fire_male_03",
        "source": {
            "path": "Assets/Avatars/Professions/Fire_Male_03/Export/Fire_Male_03_facial.fbx",
            "sha256": "1503e935bb73b3e7b7fa49e69649e981234e1628387978ad6aaa4a9d29a3c730",
            "urls": _urls("Assets/Avatars/Professions/Fire_Male_03/Export/Fire_Male_03_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Fire_Male_03/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Fire_Male_03/Textures/m134_body_color.tga",
                "sha256": "2a733267ded8cd18b749f97aa443bb8bd679734a47d6c0c3dd9dfd386e7f25dc",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_03/Textures/m134_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_03/Textures/m134_head_color.tga",
                "sha256": "21ad44e4577e848644a8eaeccb28f6dccfc122e637df4482262432ac5ac2b5c2",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_03/Textures/m134_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_03/Textures/m134_helmet_color.tga",
                "sha256": "fee1e5136c2f968f82d7f461290a98b0cf570d72d71fe0e4573758aa5aa7fee6",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_03/Textures/m134_helmet_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Fire_Male_03/Fire_Male_03.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_fire_male_04",
        "source": {
            "path": "Assets/Avatars/Professions/Fire_Male_04/Export/Fire_Male_04_facial.fbx",
            "sha256": "85a654986a1db0757c61cc4debc8760963fa3b54d7e1a3a56a7311f64db0d7f0",
            "urls": _urls("Assets/Avatars/Professions/Fire_Male_04/Export/Fire_Male_04_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Fire_Male_04/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Fire_Male_04/Textures/m135_body_color.tga",
                "sha256": "0da5075863df5d3efde893537587b5491ca0ecc74cfc64d424ec5c6157a2f737",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_04/Textures/m135_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_04/Textures/m135_flashlight_color.tga",
                "sha256": "7d4c6bf8185aca8c3f9e6b82dee30e69a1515a25651890cec8ecf5dee00f49f1",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_04/Textures/m135_flashlight_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_04/Textures/m135_head_color.tga",
                "sha256": "21ad44e4577e848644a8eaeccb28f6dccfc122e637df4482262432ac5ac2b5c2",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_04/Textures/m135_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_04/Textures/m135_helmet_color.tga",
                "sha256": "fee1e5136c2f968f82d7f461290a98b0cf570d72d71fe0e4573758aa5aa7fee6",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_04/Textures/m135_helmet_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_04/Textures/m135_mask_color.tga",
                "sha256": "a906c6f89ca3029da369799dfa06abbcaf736516367dec943dbf9d0db28da00e",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_04/Textures/m135_mask_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_04/Textures/m135_opacity_color.tga",
                "sha256": "8e5f1a4762b358d50e0a97c6a3f27cc30f5bffd84b49a6af25355556395ef919",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_04/Textures/m135_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Fire_Male_04/Fire_Male_04.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_fire_male_05",
        "source": {
            "path": "Assets/Avatars/Professions/Fire_Male_05/Export/Fire_Male_05_facial.fbx",
            "sha256": "0a094f1d029261defdde075efed5a4964784298a5b6e7e156748ad618696eaac",
            "urls": _urls("Assets/Avatars/Professions/Fire_Male_05/Export/Fire_Male_05_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Fire_Male_05/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Fire_Male_05/Textures/m136_body_color.tga",
                "sha256": "4667f05e921285e26499268874ec3aea4b0524c4c8f779d94c044f079f1a5e5f",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_05/Textures/m136_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_05/Textures/m136_head_color.tga",
                "sha256": "c79bcde065bd8d4695dc65c8761d8c5dfb81cb8ed386e202c5dde67e78701b1b",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_05/Textures/m136_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_05/Textures/m136_helmet_color.tga",
                "sha256": "b470534190dc54ce2532995383764910ddd57c5652b728517d5f16e430f57ca7",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_05/Textures/m136_helmet_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_05/Textures/m136_opacity_color.tga",
                "sha256": "d012d4b78eb757729465f79df6908c79e01383a2e7582f80e788d4e780ab2e10",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_05/Textures/m136_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Fire_Male_05/Fire_Male_05.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_fire_male_06",
        "source": {
            "path": "Assets/Avatars/Professions/Fire_Male_06/Export/Fire_Male_06_facial.fbx",
            "sha256": "d0962a19760aea37af79b705b24a99f8ebb2070585bd7da2bb3f7f68f49d9f2b",
            "urls": _urls("Assets/Avatars/Professions/Fire_Male_06/Export/Fire_Male_06_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Fire_Male_06/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Fire_Male_06/Textures/m130_body_color.tga",
                "sha256": "59d7e314327f21c3270de29f99fd5a33153b5d366fa575c7c6a68b84f368d86e",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_06/Textures/m130_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_06/Textures/m130_head_color.tga",
                "sha256": "877a62e958fd821a62b02f238e5a4cec4b10915a32192f942239bd0dc0bd8aed",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_06/Textures/m130_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_06/Textures/m130_helmet_color.tga",
                "sha256": "78527f3e7a4b26e0cababccd82e764a212f864a3814cb5245c76f769aa44b842",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_06/Textures/m130_helmet_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Fire_Male_06/Fire_Male_06.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_fire_male_07",
        "source": {
            "path": "Assets/Avatars/Professions/Fire_Male_07/Export/Fire_Male_07_facial.fbx",
            "sha256": "5b987b310cf19861d2a890932c067f36a472924cfa9a3bdbf5cfa8000f198b87",
            "urls": _urls("Assets/Avatars/Professions/Fire_Male_07/Export/Fire_Male_07_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Fire_Male_07/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Fire_Male_07/Textures/m139_body_color.tga",
                "sha256": "489db936a8b417e733ae486828a3d8a2dba5fddebeabc69ecae4952130929e63",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_07/Textures/m139_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_07/Textures/m139_flashlight_color.tga",
                "sha256": "f78efcc335e75cd8dd15e5933c171737d8d9371755355371cda659733f3e3b16",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_07/Textures/m139_flashlight_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_07/Textures/m139_head_color.tga",
                "sha256": "f5fd268e30938b5be79459079f007ee7062354cbb924213e3a7696d79d30d40e",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_07/Textures/m139_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_07/Textures/m139_helmet_color.tga",
                "sha256": "576503ea1401175496c0e09f35973124171b0c3650148ec588bb7fc447a103bf",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_07/Textures/m139_helmet_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_07/Textures/m139_mask_color.tga",
                "sha256": "a906c6f89ca3029da369799dfa06abbcaf736516367dec943dbf9d0db28da00e",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_07/Textures/m139_mask_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Fire_Male_07/Textures/m139_opacity_color.tga",
                "sha256": "8e5f1a4762b358d50e0a97c6a3f27cc30f5bffd84b49a6af25355556395ef919",
                "urls": _urls("Assets/Avatars/Professions/Fire_Male_07/Textures/m139_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Fire_Male_07/Fire_Male_07.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_gardener_male_01",
        "source": {
            "path": "Assets/Avatars/Professions/Gardener_Male_01/Export/Gardener_Male_01_facial.fbx",
            "sha256": "7a9d5b8470473a88ab740172afd939fffbaa648e63554f894a78c56211600983",
            "urls": _urls("Assets/Avatars/Professions/Gardener_Male_01/Export/Gardener_Male_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Gardener_Male_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Gardener_Male_01/Textures/m106_body_color.tga",
                "sha256": "12502994c1cac0dabe9243a5da55cb8c5252d6c1abe0936acdd67dbd8c59f992",
                "urls": _urls("Assets/Avatars/Professions/Gardener_Male_01/Textures/m106_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Gardener_Male_01/Textures/m106_head_color.tga",
                "sha256": "43c4dfb34ac7806a03410d589a60dce4c9cfff94423f3da48f1123e1ced30cf0",
                "urls": _urls("Assets/Avatars/Professions/Gardener_Male_01/Textures/m106_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Gardener_Male_01/Textures/m106_opacity_color.tga",
                "sha256": "959801169cfd2274b72d8c7a052d4b83029c5f9a8afddf8d69837361fd411cf2",
                "urls": _urls("Assets/Avatars/Professions/Gardener_Male_01/Textures/m106_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Gardener_Male_01/Gardener_Male_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_adult_01",
        "source": {
            "path": "Assets/Avatars/Adults/Male_Adult_01/Export/Male_Adult_01_facial.fbx",
            "sha256": "55771cbbcffb8204dcfe450784c8439ee27bfa48efffc48d325b55ee4bd04388",
            "urls": _urls("Assets/Avatars/Adults/Male_Adult_01/Export/Male_Adult_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Adult_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Male_Adult_01/Textures/m002_body_color.tga",
                "sha256": "6a048a6b2140a1f5293798ca286be64fd0de6d79572e1273ff5765bd578f463f",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_01/Textures/m002_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_01/Textures/m002_head_color.tga",
                "sha256": "f5b64e4894930d438f7c419c3c9d0bba1f95fa4de9af078b762ea55bfca1ab85",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_01/Textures/m002_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_01/Textures/m002_opacity_color.tga",
                "sha256": "53818d3f45519451edd2bc60d6e59cd4057ecd381827463c5503da0439d0a5cf",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_01/Textures/m002_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Adult_01/Male_Adult_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_adult_02",
        "source": {
            "path": "Assets/Avatars/Adults/Male_Adult_02/Export/Male_Adult_02_facial.fbx",
            "sha256": "0f8dea5317896e16a4490ca76f7273cdaf513cc50eb855d228826ed874a15186",
            "urls": _urls("Assets/Avatars/Adults/Male_Adult_02/Export/Male_Adult_02_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Adult_02/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Male_Adult_02/Textures/m003_body_color.tga",
                "sha256": "52ef8bad71600de972eabeab2845019cf8ce6e274f11b9c7fbd315566c51e232",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_02/Textures/m003_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_02/Textures/m003_head_color.tga",
                "sha256": "f7d7d06bc9e3bee73bb037a0c55ca2915593fa5ef7b08da3f6a59409ed5cfc8f",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_02/Textures/m003_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_02/Textures/m003_opacity_color.tga",
                "sha256": "2c0751e05d78587d3898ce60bbea8b3f23e78150b7e497b7e97fe8c66e91ee1e",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_02/Textures/m003_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Adult_02/Male_Adult_02.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_adult_03",
        "source": {
            "path": "Assets/Avatars/Adults/Male_Adult_03/Export/Male_Adult_03_facial.fbx",
            "sha256": "88aedb2f47ce68dab7ddaf1f53f6357290dc4edb69fc26e3d5fa27d18ee0785a",
            "urls": _urls("Assets/Avatars/Adults/Male_Adult_03/Export/Male_Adult_03_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Adult_03/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Male_Adult_03/Textures/m004_body_color.tga",
                "sha256": "13686c52f5a8552a7263545f22d79aeef7269112f8b48fc1e7864a13de0b045b",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_03/Textures/m004_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_03/Textures/m004_head_color.tga",
                "sha256": "96130ef4c94702d8ee6004ce7d1c48f4b5fb6383ad70410f7316ff4031b031e4",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_03/Textures/m004_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_03/Textures/m004_opacity_color.tga",
                "sha256": "7b7255ae4042577edbf3dff253b2a32231db6fe281cd8781306d9e26fcf9d03a",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_03/Textures/m004_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Adult_03/Male_Adult_03.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_adult_04",
        "source": {
            "path": "Assets/Avatars/Adults/Male_Adult_04/Export/Male_Adult_04_facial.fbx",
            "sha256": "04bf2ad65a5a8b8c377b29df1ae2b9c6a97d87376ed647ded0abb4e91d57665d",
            "urls": _urls("Assets/Avatars/Adults/Male_Adult_04/Export/Male_Adult_04_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Adult_04/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Male_Adult_04/Textures/m006_body_color.tga",
                "sha256": "8dd7a0a1de383bd295f9f6f42b4ab484b2afa4ab920521a161bd18b18c3aae0f",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_04/Textures/m006_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_04/Textures/m006_head_color.tga",
                "sha256": "e889edd96192a396efec0bf0baed370fdff4a8d3b2efdc3809722eb19cd21941",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_04/Textures/m006_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_04/Textures/m006_opacity_color.tga",
                "sha256": "3c5656dbad4872676c9469f6da09690c0e891148394165dda11b265cb2b014c0",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_04/Textures/m006_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Adult_04/Male_Adult_04.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_adult_05",
        "source": {
            "path": "Assets/Avatars/Adults/Male_Adult_05/Export/Male_Adult_05_facial.fbx",
            "sha256": "2ae6474a98d477d3c46553cb93ea3d452179afa4756db18c23e8aec97982a161",
            "urls": _urls("Assets/Avatars/Adults/Male_Adult_05/Export/Male_Adult_05_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Adult_05/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Male_Adult_05/Textures/m009_body_color.tga",
                "sha256": "cf5704a0c083d57dab9b7cfdb797d8440fffd0128c7b560b8daad15c5dbcaad7",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_05/Textures/m009_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_05/Textures/m009_head_color.tga",
                "sha256": "2ff27ddb9b4b63ec75ab121813890c34be569c26de99687cbf29e84cb814a22e",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_05/Textures/m009_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_05/Textures/m009_opacity_color.tga",
                "sha256": "959801169cfd2274b72d8c7a052d4b83029c5f9a8afddf8d69837361fd411cf2",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_05/Textures/m009_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Adult_05/Male_Adult_05.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_adult_06",
        "source": {
            "path": "Assets/Avatars/Adults/Male_Adult_06/Export/Male_Adult_06_facial.fbx",
            "sha256": "9d7b04fa670de69820ca13fa09f8ed5b4ff59e741522cc1db533e24747af8d0c",
            "urls": _urls("Assets/Avatars/Adults/Male_Adult_06/Export/Male_Adult_06_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Adult_06/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Male_Adult_06/Textures/m011_body_color.tga",
                "sha256": "f92110adc6f33c8802652e4c2f5282226e3fbee672f510b3fb765a1599dd3f91",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_06/Textures/m011_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_06/Textures/m011_head_color.tga",
                "sha256": "b3f7731c506ae105bead54cb558c366ed9e72463565f78727365e52a90b841c5",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_06/Textures/m011_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_06/Textures/m011_opacity_color.tga",
                "sha256": "7cb2146e511c1bd207f5e7f061c8b66915db1bbc15c3748c6d98469630fd346d",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_06/Textures/m011_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Adult_06/Male_Adult_06.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_adult_07",
        "source": {
            "path": "Assets/Avatars/Adults/Male_Adult_07/Export/Male_Adult_07_facial.fbx",
            "sha256": "6fbd1cd44b6145fce3caf18fdd22ccbd00fad2a019b3bf489be7e9c031269b0f",
            "urls": _urls("Assets/Avatars/Adults/Male_Adult_07/Export/Male_Adult_07_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Adult_07/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Male_Adult_07/Textures/m013_body_color.tga",
                "sha256": "60aa05b5c4bca75696619faba64e9601eb8ad13911b0ae5c541ef420a830f268",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_07/Textures/m013_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_07/Textures/m013_head_color.tga",
                "sha256": "a3db4a4013f39b2e38f307588b5353398e08b6fa017f5e2554287be19f454789",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_07/Textures/m013_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_07/Textures/m013_opacity_color.tga",
                "sha256": "d5b075decc3904150c0af6afabae65bd66ceb8a5c6b192e93557e094f9af605d",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_07/Textures/m013_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Adult_07/Male_Adult_07.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_adult_08",
        "source": {
            "path": "Assets/Avatars/Adults/Male_Adult_08/Export/Male_Adult_08_facial.fbx",
            "sha256": "a736f359d8adb61436de72fd59ba0acac4b42d18751b22ac4d3e2b574d7a71e0",
            "urls": _urls("Assets/Avatars/Adults/Male_Adult_08/Export/Male_Adult_08_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Adult_08/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Male_Adult_08/Textures/m014_body_color.tga",
                "sha256": "9b6cef05b86497ffca6f131842950341302fa170e5ce3de1c2446501be774b91",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_08/Textures/m014_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_08/Textures/m014_head_color.tga",
                "sha256": "5d3723b8d6f6175b26adb1f2d46ade55b19630c2cee1bd2e43dbd293c6fa7d38",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_08/Textures/m014_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_08/Textures/m014_opacity_color.tga",
                "sha256": "282684b09dd7e3b7b521387240855773f419a90c67ba58ff9ad478a7ec01cc93",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_08/Textures/m014_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Adult_08/Male_Adult_08.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_adult_09",
        "source": {
            "path": "Assets/Avatars/Adults/Male_Adult_09/Export/Male_Adult_09_facial.fbx",
            "sha256": "4f2c074dde9e8fe7628e497e24f97557209c1997209a5004001660dded9ed142",
            "urls": _urls("Assets/Avatars/Adults/Male_Adult_09/Export/Male_Adult_09_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Adult_09/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Male_Adult_09/Textures/m017_body_color.tga",
                "sha256": "6959a7dca441963ac10b0f86df4b3191ad5da839c16a1fc972da8464b6807b65",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_09/Textures/m017_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_09/Textures/m017_head_color.tga",
                "sha256": "5e4b4af1dc24660607fb96cebdafacae649f36d4a7bc8af99178634126664cb8",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_09/Textures/m017_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_09/Textures/m017_opacity_color.tga",
                "sha256": "510c4b20b534a1b3d488638a33319968c4108f1aac887ab50188a77980cf1bc0",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_09/Textures/m017_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Adult_09/Male_Adult_09.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_adult_10",
        "source": {
            "path": "Assets/Avatars/Adults/Male_Adult_10/Export/Male_Adult_10_facial.fbx",
            "sha256": "e62c3c1345150d4cfebf454fbcb906d3cc8f4c846f4ee63e06d6928438b409a3",
            "urls": _urls("Assets/Avatars/Adults/Male_Adult_10/Export/Male_Adult_10_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Adult_10/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Male_Adult_10/Textures/m024_body_color.tga",
                "sha256": "5424cf19d81306897f005a94e104cfff08dd0d75cba57734cc056baab85e12cb",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_10/Textures/m024_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_10/Textures/m024_head_color.tga",
                "sha256": "60e12ea8f638ddeb99f315a805b907c7ddbb5ea048234b0b1e58c5bfb8bc1dd3",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_10/Textures/m024_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_10/Textures/m024_opacity_color.tga",
                "sha256": "801be5b63549f6ca46c405a4d86c723735a7c4edcbb042c453bdb6fed31bfbdb",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_10/Textures/m024_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Adult_10/Male_Adult_10.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_adult_11",
        "source": {
            "path": "Assets/Avatars/Adults/Male_Adult_11/Export/Male_Adult_11_facial.fbx",
            "sha256": "7c58b696c6f570a13dc6cb4d22f71d7ea82884eca095549fe2122c94a7f0b857",
            "urls": _urls("Assets/Avatars/Adults/Male_Adult_11/Export/Male_Adult_11_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Adult_11/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Male_Adult_11/Textures/m001_body_color.tga",
                "sha256": "6e41493d53f3c52d59d70d0eb299b580e7e1895a599ee5843689691d20f9ca9f",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_11/Textures/m001_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_11/Textures/m001_head_color.tga",
                "sha256": "75a2f5e67d9f2c43e83f2fa29e70c1e9bd83e5f2704e563997ae914f03f9771b",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_11/Textures/m001_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Adult_11/Male_Adult_11.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_adult_12",
        "source": {
            "path": "Assets/Avatars/Adults/Male_Adult_12/Export/Male_Adult_12_facial.fbx",
            "sha256": "ef4d15accbff3e557af369bd8b6a7227ff808ab996b5c350388f081a287cbd63",
            "urls": _urls("Assets/Avatars/Adults/Male_Adult_12/Export/Male_Adult_12_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Adult_12/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Male_Adult_12/Textures/m007_body_color.tga",
                "sha256": "9e5951e67e90ade61f33c51c9673aa1b974358dac12dc0a9abdd4b281cda6b61",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_12/Textures/m007_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_12/Textures/m007_head_color.tga",
                "sha256": "164007a5ca94b3f84b04ab77a3a7bc49f65f12af4153781dcbf429589750f7c1",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_12/Textures/m007_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Adult_12/Male_Adult_12.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_adult_13",
        "source": {
            "path": "Assets/Avatars/Adults/Male_Adult_13/Export/Male_Adult_13_facial.fbx",
            "sha256": "acf0693228d3c3bca085f724aae2965c904b38d768bc0a71ba8a4606ab806549",
            "urls": _urls("Assets/Avatars/Adults/Male_Adult_13/Export/Male_Adult_13_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Adult_13/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Male_Adult_13/Textures/m010_body_color.tga",
                "sha256": "af8d799127f243c9db2134de1fe1b93d99eacee4affadf27d5af77bb57b1db89",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_13/Textures/m010_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_13/Textures/m010_head_color.tga",
                "sha256": "101064ec2886fc74a20e1c6e2b81b0c2596f25614fb5d9aa2d01cab7337e2b09",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_13/Textures/m010_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Adult_13/Male_Adult_13.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_adult_14",
        "source": {
            "path": "Assets/Avatars/Adults/Male_Adult_14/Export/Male_Adult_14_facial.fbx",
            "sha256": "b6db6c4e264dcdb8735a91158c1d5f9f182d4a2f6a77f904a59e98c6af9d33bc",
            "urls": _urls("Assets/Avatars/Adults/Male_Adult_14/Export/Male_Adult_14_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Adult_14/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Male_Adult_14/Textures/m012_body_color.tga",
                "sha256": "04b656f0f0119ca6b5a4aa00fdccc19918fd18976a446f2f192753a4e73f0147",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_14/Textures/m012_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_14/Textures/m012_head_color.tga",
                "sha256": "520e067d7c117af8471f32e6e66dd80b0e87717c1218f0a3759dfd6db504a729",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_14/Textures/m012_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Adult_14/Male_Adult_14.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_adult_15",
        "source": {
            "path": "Assets/Avatars/Adults/Male_Adult_15/Export/Male_Adult_15_facial.fbx",
            "sha256": "14d1e398fb0dc762eafa1e457cf8fc4f151aefc5b54c8b3e6093486b10bbb380",
            "urls": _urls("Assets/Avatars/Adults/Male_Adult_15/Export/Male_Adult_15_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Adult_15/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Male_Adult_15/Textures/m204_body_color.tga",
                "sha256": "6136e3b0a5f0cba8b0bec2fbaf1e8b2cdee6023acb6e342b052e077770cec4e5",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_15/Textures/m204_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_15/Textures/m204_head_color.tga",
                "sha256": "ed912ce1f56f89ef7ab24ada27fe719b628a48086f47fd84873de21e967b32c8",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_15/Textures/m204_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Adult_15/Male_Adult_15.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_adult_16",
        "source": {
            "path": "Assets/Avatars/Adults/Male_Adult_16/Export/Male_Adult_16_facial.fbx",
            "sha256": "5aa9bce9a7a0ebbcae86d7c11cf32a72cae845e60cbcec32bd27136db3668b04",
            "urls": _urls("Assets/Avatars/Adults/Male_Adult_16/Export/Male_Adult_16_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Adult_16/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Male_Adult_16/Textures/m019_body_color.tga",
                "sha256": "537b0853dcec81c6e7dba07795273fa692f468c944fb57f9c2133ca9e57ef656",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_16/Textures/m019_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_16/Textures/m019_head_color.tga",
                "sha256": "e8ca7dabfcc79b31cd7e0f0fa4f58f718dcb4e79e48dcbd8d96ee11a9c332e7b",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_16/Textures/m019_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Adult_16/Male_Adult_16.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_adult_17",
        "source": {
            "path": "Assets/Avatars/Adults/Male_Adult_17/Export/Male_Adult_17_facial.fbx",
            "sha256": "e779639155a145c027c54f7f6d91a2a82ad4be862bebee64337ef08245cb86b2",
            "urls": _urls("Assets/Avatars/Adults/Male_Adult_17/Export/Male_Adult_17_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Adult_17/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Male_Adult_17/Textures/m022_body_color.tga",
                "sha256": "7efb4d7c5214b936f2db46285d33bb6b3f47d84faf1a3f8737957d631a270215",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_17/Textures/m022_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_17/Textures/m022_head_color.tga",
                "sha256": "47ceae79a6d3760bbecf4302d5b9c647429943d48cc7ea25ac4696b363e5ea9c",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_17/Textures/m022_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Adult_17/Male_Adult_17.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_adult_18",
        "source": {
            "path": "Assets/Avatars/Adults/Male_Adult_18/Export/Male_Adult_18_facial.fbx",
            "sha256": "f7ab3722eabe11b73bda1b88787694ab46e1becff27a20474a244839fc2924fd",
            "urls": _urls("Assets/Avatars/Adults/Male_Adult_18/Export/Male_Adult_18_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Adult_18/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Male_Adult_18/Textures/m023_body_color.tga",
                "sha256": "b47dc98ae870bad036d658a1c732faf026f219eaab488317644f970184d8e7f9",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_18/Textures/m023_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_18/Textures/m023_head_color.tga",
                "sha256": "086433bf57e1e9ef8690860ecf2adeeab1c4b0e663947e9c9fd0354b8abd6ad7",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_18/Textures/m023_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Adult_18/Male_Adult_18.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_adult_19",
        "source": {
            "path": "Assets/Avatars/Adults/Male_Adult_19/Export/Male_Adult_19_facial.fbx",
            "sha256": "1f6d57d7bee1b792719b383f6d7a9136be3e55dda43cc3d308c302a966139241",
            "urls": _urls("Assets/Avatars/Adults/Male_Adult_19/Export/Male_Adult_19_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Adult_19/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Male_Adult_19/Textures/m250_body_color.tga",
                "sha256": "e9f89ed9ecde533ee6cccc9048175bedaab4da376fde2d7aca0c51859e04a3ff",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_19/Textures/m250_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_19/Textures/m250_head_color.tga",
                "sha256": "933d3ea705de75f71c09716e378714245ff07f1a7352d72aef612df56a106635",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_19/Textures/m250_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_19/Textures/m250_keffiyeh_color.tga",
                "sha256": "8d97ffdd86a9896acae38c6494cb31d79968d39f003486072abb7dec3271dd6c",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_19/Textures/m250_keffiyeh_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Adult_19/Male_Adult_19.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_adult_20",
        "source": {
            "path": "Assets/Avatars/Adults/Male_Adult_20/Export/Male_Adult_20_facial.fbx",
            "sha256": "127a8cf9ed93a530ecb24ebc06a3ed226ec460051d5090f174db2ed4096b9f82",
            "urls": _urls("Assets/Avatars/Adults/Male_Adult_20/Export/Male_Adult_20_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Adult_20/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Male_Adult_20/Textures/m027_body_color.tga",
                "sha256": "54cf6fe03676bea4cd9190ee2057c826e43f49d2f82170a92d1c0413eb153500",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_20/Textures/m027_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_20/Textures/m027_head_color.tga",
                "sha256": "61c117bea375ea983f697c5b1acdf0ebff86ff69e21c956d27d10bc4ecc9be63",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_20/Textures/m027_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Adult_20/Male_Adult_20.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_adult_21",
        "source": {
            "path": "Assets/Avatars/Adults/Male_Adult_21/Export/Male_Adult_21_facial.fbx",
            "sha256": "0a40c3183ad21e1434839fb1b046d1bd9219da661b10401d332724e106b57aca",
            "urls": _urls("Assets/Avatars/Adults/Male_Adult_21/Export/Male_Adult_21_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Adult_21/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Male_Adult_21/Textures/m251_body_color.tga",
                "sha256": "ebe2495aaa7f04b8b8ade15054fad7fa43bf5f3b326d6e7c987d042343d74746",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_21/Textures/m251_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_21/Textures/m251_head_color.tga",
                "sha256": "ef03ad94e4e21ab9892985324f40b0c0df130e30a5909dddb745e66b58789404",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_21/Textures/m251_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Male_Adult_21/Textures/m251_keffiyeh_color.tga",
                "sha256": "fede8401aa569f60c17780e2bbb23ff474579eb71e456bab9634fd6fd0757b81",
                "urls": _urls("Assets/Avatars/Adults/Male_Adult_21/Textures/m251_keffiyeh_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Adult_21/Male_Adult_21.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_child_01",
        "source": {
            "path": "Assets/Avatars/Children/Male_Child_01/Export/Male_Child_01_facial.fbx",
            "sha256": "812724cf04cf527af5b96a9196677432f4fd793237d4fe0e7d4d7d0f35cd0445",
            "urls": _urls("Assets/Avatars/Children/Male_Child_01/Export/Male_Child_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Child_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Children/Male_Child_01/Textures/cm001_body_color.tga",
                "sha256": "30af27bae0b425b2ab06f41fffd5c8aef0beca45e94ebb5c6f0c6e73ca808041",
                "urls": _urls("Assets/Avatars/Children/Male_Child_01/Textures/cm001_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Children/Male_Child_01/Textures/cm001_head_color.tga",
                "sha256": "8bba0067268dd0b6e17a46a5b2c8090fc149e06776ac29caa89a22f497180580",
                "urls": _urls("Assets/Avatars/Children/Male_Child_01/Textures/cm001_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Child_01/Male_Child_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_male_child_02",
        "source": {
            "path": "Assets/Avatars/Children/Male_Child_02/Export/Male_Child_02_facial.fbx",
            "sha256": "7a16e9a900e0fb69150f4ea1bff257ce9f934131241a5ad5539b3232916478c4",
            "urls": _urls("Assets/Avatars/Children/Male_Child_02/Export/Male_Child_02_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Male_Child_02/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Children/Male_Child_02/Textures/cm012_body_color.tga",
                "sha256": "a8afceb587a4ad75feb36ae6e96a3b0277c9b2d3dde4ccbba4b234c53dfec54a",
                "urls": _urls("Assets/Avatars/Children/Male_Child_02/Textures/cm012_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Children/Male_Child_02/Textures/cm012_head_color.tga",
                "sha256": "4ddbd91b84838360cfc75324b2b34b910c0a939fe470801e94585392e3fbd6a5",
                "urls": _urls("Assets/Avatars/Children/Male_Child_02/Textures/cm012_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Male_Child_02/Male_Child_02.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_medical_female_01",
        "source": {
            "path": "Assets/Avatars/Professions/Medical_Female_01/Export/Medical_Female_01_facial.fbx",
            "sha256": "4a0d0ed965b78c6112d55a3c9fbeba0bf3326492c7c209971239bb1412057ebe",
            "urls": _urls("Assets/Avatars/Professions/Medical_Female_01/Export/Medical_Female_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Medical_Female_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Medical_Female_01/Textures/f152_body_color.tga",
                "sha256": "4a77f4d66a566c535da9c6d10e79057e1a8dab30ff27c88f8613328ef6c323d8",
                "urls": _urls("Assets/Avatars/Professions/Medical_Female_01/Textures/f152_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Medical_Female_01/Textures/f152_head_color.tga",
                "sha256": "8dd641084b5d856eb38d801c97ebd69d601efdc9a9720ba7f6bd556ddd03d0cc",
                "urls": _urls("Assets/Avatars/Professions/Medical_Female_01/Textures/f152_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Medical_Female_01/Textures/f152_opacity_color.tga",
                "sha256": "07d5e246c49b95a15c336e4135d1d9a5cebfe2e3cb68b6041346ddf8c61b12f0",
                "urls": _urls("Assets/Avatars/Professions/Medical_Female_01/Textures/f152_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Medical_Female_01/Medical_Female_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_medical_female_02",
        "source": {
            "path": "Assets/Avatars/Professions/Medical_Female_02/Export/Medical_Female_02_facial.fbx",
            "sha256": "be5df319e69e820802db7cddc97d5b63aef35da5d5963bdf3fee31978ee82150",
            "urls": _urls("Assets/Avatars/Professions/Medical_Female_02/Export/Medical_Female_02_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Medical_Female_02/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Medical_Female_02/Textures/f153_body_color.tga",
                "sha256": "9731d55e2bcf431edfa48d655b8d77a85fec4660ef227caaeb5115a8c73574aa",
                "urls": _urls("Assets/Avatars/Professions/Medical_Female_02/Textures/f153_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Medical_Female_02/Textures/f153_head_color.tga",
                "sha256": "b4bd5494901c7a8cbc1c4df2083fed3091e8d00b57641ebfdd84a7951f623bc8",
                "urls": _urls("Assets/Avatars/Professions/Medical_Female_02/Textures/f153_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Medical_Female_02/Textures/f153_opacity_color.tga",
                "sha256": "d6bb4ddde05c1dcddd829db99e0f0ef4416d05cdb94e1e6770779724aa3f696f",
                "urls": _urls("Assets/Avatars/Professions/Medical_Female_02/Textures/f153_opacity_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Medical_Female_02/Textures/f153_stetoskop_color.tga",
                "sha256": "d480d0e5da84ee1a2f5824d74078011eac9feaf37621cacf8e77f9631e1c63e7",
                "urls": _urls("Assets/Avatars/Professions/Medical_Female_02/Textures/f153_stetoskop_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Medical_Female_02/Medical_Female_02.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_medical_female_03",
        "source": {
            "path": "Assets/Avatars/Professions/Medical_Female_03/Export/Medical_Female_03_facial.fbx",
            "sha256": "91215ab4d29df2e7f7d6a71eb2024ea9a3c6e8f0e468896b85306762590f1fd8",
            "urls": _urls("Assets/Avatars/Professions/Medical_Female_03/Export/Medical_Female_03_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Medical_Female_03/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Medical_Female_03/Textures/f154_body_color_blue.tga",
                "sha256": "782d59ce0dd0b12a1fbf45da68f85da1ab1d0578ba95110e2e2de80ba8ca1fa5",
                "urls": _urls("Assets/Avatars/Professions/Medical_Female_03/Textures/f154_body_color_blue.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Medical_Female_03/Textures/f154_head_color.tga",
                "sha256": "10a2a0f83b86578ebeb18de4916dea2db6bcba8fc05867149e37fc7f91bd9f38",
                "urls": _urls("Assets/Avatars/Professions/Medical_Female_03/Textures/f154_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Medical_Female_03/Textures/f154_opacity_color.tga",
                "sha256": "868688524e4427758e716da5cc9bc3a6c6b35cf640e4fbe81c99618a750babf4",
                "urls": _urls("Assets/Avatars/Professions/Medical_Female_03/Textures/f154_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Medical_Female_03/Medical_Female_03.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_medical_male_01",
        "source": {
            "path": "Assets/Avatars/Professions/Medical_Male_01/Export/Medical_Male_01_facial.fbx",
            "sha256": "c91b819cecd68c806cc8e20a936ccd005cd0c6435cab06ab65769edf0992ae8d",
            "urls": _urls("Assets/Avatars/Professions/Medical_Male_01/Export/Medical_Male_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Medical_Male_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Medical_Male_01/Textures/m152_body_color.tga",
                "sha256": "717b4569cac7b96fc8eadc4de001156af9f86138f4cc80764d1642024e91c145",
                "urls": _urls("Assets/Avatars/Professions/Medical_Male_01/Textures/m152_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Medical_Male_01/Textures/m152_head_color.tga",
                "sha256": "2422f9dacdbbe78a3c5ac2f593a541ab324ec41c8c65993f120a6864ab50c8f8",
                "urls": _urls("Assets/Avatars/Professions/Medical_Male_01/Textures/m152_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Medical_Male_01/Textures/m152_opacity_color.tga",
                "sha256": "7793ea45a31c2153cf1ef7319ce67c60fd6c84d59767ceb3e9f7f88160a720d9",
                "urls": _urls("Assets/Avatars/Professions/Medical_Male_01/Textures/m152_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Medical_Male_01/Medical_Male_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_medical_male_02",
        "source": {
            "path": "Assets/Avatars/Professions/Medical_Male_02/Export/Medical_Male_02_facial.fbx",
            "sha256": "02c87e50babd4c22f63d5aeb7387e130ef6219d18734ecd9c00b22c1fb0d9a94",
            "urls": _urls("Assets/Avatars/Professions/Medical_Male_02/Export/Medical_Male_02_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Medical_Male_02/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Medical_Male_02/Textures/m154_body_color_blue.tga",
                "sha256": "6fe8e5b0a9a6ce151ee79752f99b1b43936037892f32bea27bfb4b8821c1c195",
                "urls": _urls("Assets/Avatars/Professions/Medical_Male_02/Textures/m154_body_color_blue.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Medical_Male_02/Textures/m154_head_color.tga",
                "sha256": "f7ac8fc87c1d8fb37840f6729b903f2ef76cbcfde5e02a784167b8eb3006a75a",
                "urls": _urls("Assets/Avatars/Professions/Medical_Male_02/Textures/m154_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Medical_Male_02/Textures/m154_opacity_color.tga",
                "sha256": "7cb2146e511c1bd207f5e7f061c8b66915db1bbc15c3748c6d98469630fd346d",
                "urls": _urls("Assets/Avatars/Professions/Medical_Male_02/Textures/m154_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Medical_Male_02/Medical_Male_02.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_medical_male_03",
        "source": {
            "path": "Assets/Avatars/Professions/Medical_Male_03/Export/Medical_Male_03_facial.fbx",
            "sha256": "cf31f7700cf3278228c94726f8da2150092b698322afd29df267028d0e5503c4",
            "urls": _urls("Assets/Avatars/Professions/Medical_Male_03/Export/Medical_Male_03_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Medical_Male_03/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Medical_Male_03/Textures/m153_body_color.tga",
                "sha256": "0684fadbe2eae7f98a2dae333b495cc3321174c0c1e618523eef071b24efeb44",
                "urls": _urls("Assets/Avatars/Professions/Medical_Male_03/Textures/m153_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Medical_Male_03/Textures/m153_head_color.tga",
                "sha256": "5fef414d2953b8b696fe065364089c695d8a3ef3ae2b55edd29afbc7992b4ce3",
                "urls": _urls("Assets/Avatars/Professions/Medical_Male_03/Textures/m153_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Medical_Male_03/Textures/m153_stetoskop_color.tga",
                "sha256": "d480d0e5da84ee1a2f5824d74078011eac9feaf37621cacf8e77f9631e1c63e7",
                "urls": _urls("Assets/Avatars/Professions/Medical_Male_03/Textures/m153_stetoskop_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Medical_Male_03/Medical_Male_03.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_medical_male_04",
        "source": {
            "path": "Assets/Avatars/Professions/Medical_Male_04/Export/Medical_Male_04_facial.fbx",
            "sha256": "c1cbcdfc641c6c2078d6383ccfec8e292dd7d24bdf6e1cac963cedebd73a1d56",
            "urls": _urls("Assets/Avatars/Professions/Medical_Male_04/Export/Medical_Male_04_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Medical_Male_04/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Medical_Male_04/Textures/m162_body_color.tga",
                "sha256": "e4c94f19f7f9ca05485f1786c92871e4eddb30633ab01c38b282194dd435572c",
                "urls": _urls("Assets/Avatars/Professions/Medical_Male_04/Textures/m162_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Medical_Male_04/Textures/m162_head_color.tga",
                "sha256": "35f616c20e0b809605c9d63457e60af25e60e901bc19f2326d21cbc74d04904a",
                "urls": _urls("Assets/Avatars/Professions/Medical_Male_04/Textures/m162_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Medical_Male_04/Textures/m162_protection_color.tga",
                "sha256": "32590d1f0de6155e936b189fd3ade5daa8cb1cdec8f9e5bb0f2be10222d1e1ba",
                "urls": _urls("Assets/Avatars/Professions/Medical_Male_04/Textures/m162_protection_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Medical_Male_04/Medical_Male_04.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_medical_male_05",
        "source": {
            "path": "Assets/Avatars/Professions/Medical_Male_05/Export/Medical_Male_05_facial.fbx",
            "sha256": "05b14a20ada4abd0c47b605746038a932199fce3bb1e8af3926499b17c70a5f6",
            "urls": _urls("Assets/Avatars/Professions/Medical_Male_05/Export/Medical_Male_05_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Medical_Male_05/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Medical_Male_05/Textures/m163_body_color.tga",
                "sha256": "972d6bb16a114e8ecea273092287c8d5bc48b9680072416622a1da04058d4d50",
                "urls": _urls("Assets/Avatars/Professions/Medical_Male_05/Textures/m163_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Medical_Male_05/Textures/m163_head_color.tga",
                "sha256": "1abe3f5a6b8ffca4de39dbe75f1cf511dcce152f97b9264517a531a3327db7e9",
                "urls": _urls("Assets/Avatars/Professions/Medical_Male_05/Textures/m163_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Medical_Male_05/Textures/m163_protection_color.tga",
                "sha256": "8d6f350030e7932785e44177df60e27279e82d3efaa88e3f1681f7812cb53e46",
                "urls": _urls("Assets/Avatars/Professions/Medical_Male_05/Textures/m163_protection_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Medical_Male_05/Medical_Male_05.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_military_female_01",
        "source": {
            "path": "Assets/Avatars/Professions/Military_Female_01/Export/Military_Female_01_facial.fbx",
            "sha256": "2deb727b827b1d6c44379b08d2d5fa9da5b2606ad4b42f61a5a5d5449c54f8d1",
            "urls": _urls("Assets/Avatars/Professions/Military_Female_01/Export/Military_Female_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Military_Female_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Military_Female_01/Textures/sf003_body_color_acu.tga",
                "sha256": "48ca7fafcad34093f9820343efea471fd4aa917a43b98a883c5c75b4b0a2bbe9",
                "urls": _urls("Assets/Avatars/Professions/Military_Female_01/Textures/sf003_body_color_acu.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Military_Female_01/Textures/sf003_equipment_color_acu.tga",
                "sha256": "745c88ba0b084397b5def5888b70a9ed4fc637b5ab11573485ff0b8ce830911a",
                "urls": _urls("Assets/Avatars/Professions/Military_Female_01/Textures/sf003_equipment_color_acu.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Military_Female_01/Textures/sf003_head_color.tga",
                "sha256": "cf0b85248e09c2782d1ab52e5b0a38581e3620cda6d7dfdb7a69b3cd69c6656f",
                "urls": _urls("Assets/Avatars/Professions/Military_Female_01/Textures/sf003_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Military_Female_01/Textures/sf003_helmet_color_acu.tga",
                "sha256": "ea219a96acc0df18fb493e9a97f095f887f2ee293ac39c9932c5b9aa21461ce5",
                "urls": _urls("Assets/Avatars/Professions/Military_Female_01/Textures/sf003_helmet_color_acu.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Military_Female_01/Military_Female_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_military_female_02",
        "source": {
            "path": "Assets/Avatars/Professions/Military_Female_02/Export/Military_Female_02_facial.fbx",
            "sha256": "41ccbcc6ef184c5993d9555bcf7e2cfe78fbf3d131a4b0cf45a0bceb115beb9a",
            "urls": _urls("Assets/Avatars/Professions/Military_Female_02/Export/Military_Female_02_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Military_Female_02/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Military_Female_02/Textures/sf004_body_color_acu.tga",
                "sha256": "48ca7fafcad34093f9820343efea471fd4aa917a43b98a883c5c75b4b0a2bbe9",
                "urls": _urls("Assets/Avatars/Professions/Military_Female_02/Textures/sf004_body_color_acu.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Military_Female_02/Textures/sf004_equipment_color_acu.tga",
                "sha256": "745c88ba0b084397b5def5888b70a9ed4fc637b5ab11573485ff0b8ce830911a",
                "urls": _urls("Assets/Avatars/Professions/Military_Female_02/Textures/sf004_equipment_color_acu.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Military_Female_02/Textures/sf004_head_color.tga",
                "sha256": "8a4f4762f69b67a4f40e80436b66e359d319606874895e0e02e51aba15a9ffd2",
                "urls": _urls("Assets/Avatars/Professions/Military_Female_02/Textures/sf004_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Military_Female_02/Textures/sf004_helmet_color_acu.tga",
                "sha256": "ea219a96acc0df18fb493e9a97f095f887f2ee293ac39c9932c5b9aa21461ce5",
                "urls": _urls("Assets/Avatars/Professions/Military_Female_02/Textures/sf004_helmet_color_acu.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Military_Female_02/Military_Female_02.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_military_male_01",
        "source": {
            "path": "Assets/Avatars/Professions/Military_Male_01/Export/Military_Male_01_facial.fbx",
            "sha256": "18e1beb542aa2de13757988523849b3987927f9ae14bb5269d95d4c87c9794a6",
            "urls": _urls("Assets/Avatars/Professions/Military_Male_01/Export/Military_Male_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Military_Male_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Military_Male_01/Textures/sm002_body_color_acu.tga",
                "sha256": "40a1afc4dfac8bebf1c61c36819a17fbe3bda0a3132da0b3a1aca3792e79d32d",
                "urls": _urls("Assets/Avatars/Professions/Military_Male_01/Textures/sm002_body_color_acu.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Military_Male_01/Textures/sm002_combat_knife_color.tga",
                "sha256": "d5c5859086d45d11e499716722378675b2e8d9af2171c891258e5db1f9e5abd6",
                "urls": _urls("Assets/Avatars/Professions/Military_Male_01/Textures/sm002_combat_knife_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Military_Male_01/Textures/sm002_equipment_color_acu.tga",
                "sha256": "e90b760549eda17b25b79cbfc2a831212a2791dd738bcea08f3e8941f0b0cfe3",
                "urls": _urls("Assets/Avatars/Professions/Military_Male_01/Textures/sm002_equipment_color_acu.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Military_Male_01/Textures/sm002_head_color.tga",
                "sha256": "b936215716e3caeed3f6a1d2462bef885022e11593659f4ddf531a138ed5ddcd",
                "urls": _urls("Assets/Avatars/Professions/Military_Male_01/Textures/sm002_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Military_Male_01/Textures/sm002_helmet_color_acu.tga",
                "sha256": "a36cd586d57d01a6febfd3ade796437a4507196595b93e65285d73a1d3eeb414",
                "urls": _urls("Assets/Avatars/Professions/Military_Male_01/Textures/sm002_helmet_color_acu.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Military_Male_01/Military_Male_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_military_male_02",
        "source": {
            "path": "Assets/Avatars/Professions/Military_Male_02/Export/Military_Male_02_facial.fbx",
            "sha256": "fb99df1bb7982f6b49bfbb269cbf8656188d7ef3f3edfb58e4ca96f9e6259dd9",
            "urls": _urls("Assets/Avatars/Professions/Military_Male_02/Export/Military_Male_02_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Military_Male_02/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Military_Male_02/Textures/sm024_body_color_acu.tga",
                "sha256": "cec15838f0ff7df44a8b2ad638080fa514ae16573bfdb67f9dea10fa62825c36",
                "urls": _urls("Assets/Avatars/Professions/Military_Male_02/Textures/sm024_body_color_acu.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Military_Male_02/Textures/sm024_head_color_acu.tga",
                "sha256": "22bc144187842cfe5971aa98ab8ed57145e124302d3b537180670608c6d5214e",
                "urls": _urls("Assets/Avatars/Professions/Military_Male_02/Textures/sm024_head_color_acu.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Military_Male_02/Military_Male_02.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_military_male_03",
        "source": {
            "path": "Assets/Avatars/Professions/Military_Male_03/Export/Military_Male_03_facial.fbx",
            "sha256": "cb26bfdf2ce082e5ae8618df6b51aef7587ce38eab58a14721079d9ae70770d0",
            "urls": _urls("Assets/Avatars/Professions/Military_Male_03/Export/Military_Male_03_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Military_Male_03/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Military_Male_03/Textures/sm004_body_color_acu.tga",
                "sha256": "2c3ac8eda7354b6947b891d7a4a0bc066b356a4047885586ca039afe21423e89",
                "urls": _urls("Assets/Avatars/Professions/Military_Male_03/Textures/sm004_body_color_acu.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Military_Male_03/Textures/sm004_equipment_color_acu.tga",
                "sha256": "5386a136c17450f80618daac71009419f1bbdc3237fe7c9c75c008b08fd68433",
                "urls": _urls("Assets/Avatars/Professions/Military_Male_03/Textures/sm004_equipment_color_acu.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Military_Male_03/Textures/sm004_head_color.tga",
                "sha256": "7a8720e76a4a8e2af1926b6f1192880970d64aaa5282dd06c9cae74812767ba4",
                "urls": _urls("Assets/Avatars/Professions/Military_Male_03/Textures/sm004_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Military_Male_03/Textures/sm004_helmet_color_acu.tga",
                "sha256": "a2ede6613f41f1604cd483983df43dc28d57ea9d05b52f47287daf22e0a03220",
                "urls": _urls("Assets/Avatars/Professions/Military_Male_03/Textures/sm004_helmet_color_acu.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Military_Male_03/Textures/sm004_pistol_color.tga",
                "sha256": "1077541548beb539ac04be4bb09481cfed9c0e350cfa5f82089143cf0c9f27ff",
                "urls": _urls("Assets/Avatars/Professions/Military_Male_03/Textures/sm004_pistol_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Military_Male_03/Military_Male_03.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_military_male_04",
        "source": {
            "path": "Assets/Avatars/Professions/Military_Male_04/Export/Military_Male_04_facial.fbx",
            "sha256": "14ad51859e403c2799614597e12de38085a98413294f608d32211efe058c9036",
            "urls": _urls("Assets/Avatars/Professions/Military_Male_04/Export/Military_Male_04_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Military_Male_04/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Military_Male_04/Textures/sm005_body_color_acu.tga",
                "sha256": "f736e22bd33a4996e90d7c6aa81e28b46ed28de1f2f2f95f239e26b5f95b16e9",
                "urls": _urls("Assets/Avatars/Professions/Military_Male_04/Textures/sm005_body_color_acu.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Military_Male_04/Textures/sm005_equipment_color_acu.tga",
                "sha256": "d42653a12b8df56fa63e139c60520d61ef0f34a5aff4a85ff938db272ae0d1d0",
                "urls": _urls("Assets/Avatars/Professions/Military_Male_04/Textures/sm005_equipment_color_acu.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Military_Male_04/Textures/sm005_head_color.tga",
                "sha256": "3cdc18015459e621fa484d3c35095e0c531898f12bdea1ba7865f2150a5cd011",
                "urls": _urls("Assets/Avatars/Professions/Military_Male_04/Textures/sm005_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Military_Male_04/Textures/sm005_helmet_color_acu.tga",
                "sha256": "644e2ad43078f67e11fd904b2d7a40e22e73d95b70bbda4a11d3b083fc1f376a",
                "urls": _urls("Assets/Avatars/Professions/Military_Male_04/Textures/sm005_helmet_color_acu.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Military_Male_04/Military_Male_04.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_military_male_05",
        "source": {
            "path": "Assets/Avatars/Professions/Military_Male_05/Export/Military_Male_05_facial.fbx",
            "sha256": "ccf5a55d98aebe102149bbfd045b289872b3cf7a011011fd007c5c8f5e8d6454",
            "urls": _urls("Assets/Avatars/Professions/Military_Male_05/Export/Military_Male_05_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Military_Male_05/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Military_Male_05/Textures/sm022_body_color_acu.tga",
                "sha256": "df682268c7684cdc506644ead2b055a7389a50545642361ca2b29bebb25b43ff",
                "urls": _urls("Assets/Avatars/Professions/Military_Male_05/Textures/sm022_body_color_acu.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Military_Male_05/Textures/sm022_head_color_acu.tga",
                "sha256": "7f2512dfaaa56b9044c109805a7c5dbf479aec7ad4ea7eca198a9ea99184d42e",
                "urls": _urls("Assets/Avatars/Professions/Military_Male_05/Textures/sm022_head_color_acu.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Military_Male_05/Military_Male_05.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_military_male_06",
        "source": {
            "path": "Assets/Avatars/Professions/Military_Male_06/Export/Military_Male_06_facial.fbx",
            "sha256": "df5f3974a84e583c82dfaf930cfbff3024ea6b6a101bea668dafbefbd5328959",
            "urls": _urls("Assets/Avatars/Professions/Military_Male_06/Export/Military_Male_06_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Military_Male_06/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Military_Male_06/Textures/sm021_body_color_acu.tga",
                "sha256": "b990b540668216ea6c3b44d9412fece8d5001cac9466d2c098858257ace83acb",
                "urls": _urls("Assets/Avatars/Professions/Military_Male_06/Textures/sm021_body_color_acu.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Military_Male_06/Textures/sm021_head_color_acu.tga",
                "sha256": "cdb4386927196fd07f28ee524d36bb0d07766f435e0b77b018b16f9a4dfa023c",
                "urls": _urls("Assets/Avatars/Professions/Military_Male_06/Textures/sm021_head_color_acu.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Military_Male_06/Military_Male_06.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_pilot_female_01",
        "source": {
            "path": "Assets/Avatars/Professions/Pilot_Female_01/Export/Pilot_Female_01_facial.fbx",
            "sha256": "c56aec909ae3ffeca43b6f2c24e2dcadea2079991bdc07862008c6c07130726f",
            "urls": _urls("Assets/Avatars/Professions/Pilot_Female_01/Export/Pilot_Female_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Pilot_Female_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Pilot_Female_01/Textures/f168_body_color.tga",
                "sha256": "546c25b285897fb209dd602acd48f25f630cce4f464b389faa9aaa346b95c3b0",
                "urls": _urls("Assets/Avatars/Professions/Pilot_Female_01/Textures/f168_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Pilot_Female_01/Textures/f168_hat_color.tga",
                "sha256": "9d35c29a2db11a0e2d3f3a5a8f0df148dccb27bf57288eb2e29937e380b7a948",
                "urls": _urls("Assets/Avatars/Professions/Pilot_Female_01/Textures/f168_hat_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Pilot_Female_01/Textures/f168_head_color.tga",
                "sha256": "23ae16d91cd2e44102edbb50d3621262aae7e179e64957a1ae81bf80c90eeba4",
                "urls": _urls("Assets/Avatars/Professions/Pilot_Female_01/Textures/f168_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Pilot_Female_01/Pilot_Female_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_pilot_female_02",
        "source": {
            "path": "Assets/Avatars/Professions/Pilot_Female_02/Export/Pilot_Female_02_facial.fbx",
            "sha256": "e9c34673253e932df8114b402747b0fda083b0b9a21a42853b168ee5154d7054",
            "urls": _urls("Assets/Avatars/Professions/Pilot_Female_02/Export/Pilot_Female_02_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Pilot_Female_02/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Pilot_Female_02/Textures/f169_body_color.tga",
                "sha256": "e3d531127ef92a9a40c73222b0a15b8bf8e95da06084b1626c2409a9f8dbcadc",
                "urls": _urls("Assets/Avatars/Professions/Pilot_Female_02/Textures/f169_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Pilot_Female_02/Textures/f169_hat_color.tga",
                "sha256": "9d35c29a2db11a0e2d3f3a5a8f0df148dccb27bf57288eb2e29937e380b7a948",
                "urls": _urls("Assets/Avatars/Professions/Pilot_Female_02/Textures/f169_hat_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Pilot_Female_02/Textures/f169_head_color.tga",
                "sha256": "8a4f4762f69b67a4f40e80436b66e359d319606874895e0e02e51aba15a9ffd2",
                "urls": _urls("Assets/Avatars/Professions/Pilot_Female_02/Textures/f169_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Pilot_Female_02/Pilot_Female_02.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_pilot_male_01",
        "source": {
            "path": "Assets/Avatars/Professions/Pilot_Male_01/Export/Pilot_Male_01_facial.fbx",
            "sha256": "8b0c5514cf55e9988ab638a725771fadabadb254e8f93b44c6849a805afd89d2",
            "urls": _urls("Assets/Avatars/Professions/Pilot_Male_01/Export/Pilot_Male_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Pilot_Male_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Pilot_Male_01/Textures/m150_body_color.tga",
                "sha256": "7a53f6676b6b38a70f289f8d4c555a7447fcb04c389cb1e354ff97f57d470031",
                "urls": _urls("Assets/Avatars/Professions/Pilot_Male_01/Textures/m150_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Pilot_Male_01/Textures/m150_head_color.tga",
                "sha256": "2b944425548da498e71ea809ce759f8cb53df0163b762227cacf05eb3085eea2",
                "urls": _urls("Assets/Avatars/Professions/Pilot_Male_01/Textures/m150_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Pilot_Male_01/Pilot_Male_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_pilot_male_02",
        "source": {
            "path": "Assets/Avatars/Professions/Pilot_Male_02/Export/Pilot_Male_02_facial.fbx",
            "sha256": "3a47655e249915426b638b0e3030b2cda0396bd0598b370cf5907af8dac6dc4f",
            "urls": _urls("Assets/Avatars/Professions/Pilot_Male_02/Export/Pilot_Male_02_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Pilot_Male_02/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Pilot_Male_02/Textures/m151_body_color.tga",
                "sha256": "58f1b07018d0d47113585fdf1b232fabacad8409850d8a85992cec241463b5b1",
                "urls": _urls("Assets/Avatars/Professions/Pilot_Male_02/Textures/m151_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Pilot_Male_02/Textures/m151_head_color.tga",
                "sha256": "57a385f6a14deafa51cafb5af7cb6a18af42faffe827841952d4dbc3f5fabb22",
                "urls": _urls("Assets/Avatars/Professions/Pilot_Male_02/Textures/m151_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Pilot_Male_02/Pilot_Male_02.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_pilot_male_03",
        "source": {
            "path": "Assets/Avatars/Professions/Pilot_Male_03/Export/Pilot_Male_03_facial.fbx",
            "sha256": "1ea70cfd7e5b514f7a49b786ac7739374ae8d81a2bb2ee7d1a81abb846dae058",
            "urls": _urls("Assets/Avatars/Professions/Pilot_Male_03/Export/Pilot_Male_03_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Pilot_Male_03/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Pilot_Male_03/Textures/m167_body_color.tga",
                "sha256": "aa2492306f47d261d4be8c184c07b6f391d1f8a10e4e84a2dbbe24df0e20c778",
                "urls": _urls("Assets/Avatars/Professions/Pilot_Male_03/Textures/m167_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Pilot_Male_03/Textures/m167_head_color.tga",
                "sha256": "3dbb7c0ff435b91e568708f931333428b64797bd89bf04ccaf3a85d494d13dc5",
                "urls": _urls("Assets/Avatars/Professions/Pilot_Male_03/Textures/m167_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Pilot_Male_03/Pilot_Male_03.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_police_female_01",
        "source": {
            "path": "Assets/Avatars/Professions/Police_Female_01/Export/Police_Female_01_facial.fbx",
            "sha256": "446e22a325236cf7923807465669e6ba593078f4399cf225121eacfc7d673f0b",
            "urls": _urls("Assets/Avatars/Professions/Police_Female_01/Export/Police_Female_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Police_Female_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Police_Female_01/Textures/m157_body_color.tga",
                "sha256": "7a262ecaa5fb79985c7ceb98ebb192b136b26cbe25c56b1fe8f6d8520cb23fb3",
                "urls": _urls("Assets/Avatars/Professions/Police_Female_01/Textures/m157_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Female_01/Textures/m157_equipment_color.tga",
                "sha256": "9c17a7c8f141901887b132e9a10798f4dc99312c8c256798bbe59dc33cb0caaf",
                "urls": _urls("Assets/Avatars/Professions/Police_Female_01/Textures/m157_equipment_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Female_01/Textures/m157_head_color.tga",
                "sha256": "30c15f6a0768620203008a7fc2d55b99372bd76cb38900c1053d076b3ab78367",
                "urls": _urls("Assets/Avatars/Professions/Police_Female_01/Textures/m157_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Female_01/Textures/m157_helmet_color.tga",
                "sha256": "bf0d5f74038e8fc6d2cc856ee7f9ce75d3fb7b59071ad25a3d2d70b0e9e072cd",
                "urls": _urls("Assets/Avatars/Professions/Police_Female_01/Textures/m157_helmet_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Female_01/Textures/m157_machinegun_color.tga",
                "sha256": "afeb2324d13a947a78ff33a4d83ad16d6cd406d21196e2260760a929ed2b0f58",
                "urls": _urls("Assets/Avatars/Professions/Police_Female_01/Textures/m157_machinegun_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Female_01/Textures/m157_opacity_color.tga",
                "sha256": "3db73df752cbbaa3f63030c80d152307b580d2f965498bf747a810334d8be43a",
                "urls": _urls("Assets/Avatars/Professions/Police_Female_01/Textures/m157_opacity_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Female_01/Textures/m157_pistol_color.tga",
                "sha256": "2e0b09d0c0fda8d43a7993de1f25ab42d4c4e028d69f47fa8f08e235d0386f3e",
                "urls": _urls("Assets/Avatars/Professions/Police_Female_01/Textures/m157_pistol_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Female_01/Textures/m157_shotgun_color.tga",
                "sha256": "50b9e69a7ad55bdaece0a7bc42ab32a17824e6ba8d97adcd5fc47bac830de963",
                "urls": _urls("Assets/Avatars/Professions/Police_Female_01/Textures/m157_shotgun_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Police_Female_01/Police_Female_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_police_male_01",
        "source": {
            "path": "Assets/Avatars/Professions/Police_Male_01/Export/Police_Male_01_facial.fbx",
            "sha256": "0c90a1514ed460c80df263c4b56da45963fa1e74d83cbb5b613cb0744ed126ae",
            "urls": _urls("Assets/Avatars/Professions/Police_Male_01/Export/Police_Male_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Police_Male_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Police_Male_01/Textures/m220_body_color.tga",
                "sha256": "56f512cf0ec2c2ec1395a2ec44a97d6d155fd1b56cb63768c6bb61ef899c6b29",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_01/Textures/m220_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Male_01/Textures/m220_equipment_color.tga",
                "sha256": "49b76a3683b85fa68978d29d2cfc098b8ae0bc7c6e95aae92c47941a5e6fd33d",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_01/Textures/m220_equipment_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Male_01/Textures/m220_head_color.tga",
                "sha256": "7576a629adfba8eb6198a5b75cd97f4820081e29d5d4e05518e83df0e5fb4262",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_01/Textures/m220_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Male_01/Textures/m220_pistol_color.tga",
                "sha256": "2e0b09d0c0fda8d43a7993de1f25ab42d4c4e028d69f47fa8f08e235d0386f3e",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_01/Textures/m220_pistol_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Police_Male_01/Police_Male_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_police_male_02",
        "source": {
            "path": "Assets/Avatars/Professions/Police_Male_02/Export/Police_Male_02_facial.fbx",
            "sha256": "44d8605260390d72ee439db7636a5902ba3ef718da316755866f7d58779c8546",
            "urls": _urls("Assets/Avatars/Professions/Police_Male_02/Export/Police_Male_02_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Police_Male_02/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Police_Male_02/Textures/m158_body_color.tga",
                "sha256": "3b1ef3bc24d4a44accfae161b0b7b8e68131e4692396cc1ef774c9f99d870c9e",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_02/Textures/m158_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Male_02/Textures/m158_equipment_color.tga",
                "sha256": "b63c7e532a29314f827b02667634837f0d26103879015c51bc015dfd40a318ac",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_02/Textures/m158_equipment_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Male_02/Textures/m158_head_color.tga",
                "sha256": "6b1633e569402f7dc92c6ce42491dc58dc29276814eb4a2509df651246875f97",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_02/Textures/m158_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Male_02/Textures/m158_helmet_color.tga",
                "sha256": "274e150387baf7454ca31464e06dc9a095b6149b5448b576ce510e1fa27c4cca",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_02/Textures/m158_helmet_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Male_02/Textures/m158_opacity_color.tga",
                "sha256": "f449a0249ba230d58f39a1c6ecf6880824b3d67d9df16f67b5c7d33cc7b8d18b",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_02/Textures/m158_opacity_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Male_02/Textures/m158_pistol_color.tga",
                "sha256": "2e0b09d0c0fda8d43a7993de1f25ab42d4c4e028d69f47fa8f08e235d0386f3e",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_02/Textures/m158_pistol_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Police_Male_02/Police_Male_02.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_police_male_03",
        "source": {
            "path": "Assets/Avatars/Professions/Police_Male_03/Export/Police_Male_03_facial.fbx",
            "sha256": "b6080a4b439287532e50a6132bf32e237de1b9a4cb9848f2cd3becb9ff048b8a",
            "urls": _urls("Assets/Avatars/Professions/Police_Male_03/Export/Police_Male_03_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Police_Male_03/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Police_Male_03/Textures/m156_body_color.tga",
                "sha256": "d1ce582db42a2488ec25dcfad74a7a778de3932f0ca085699860117f9e3dc198",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_03/Textures/m156_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Male_03/Textures/m156_equipment_color.tga",
                "sha256": "f2d4a94f9697ebec12be664a8a48502c911faa188fdf379c25010384f2cac7fb",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_03/Textures/m156_equipment_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Male_03/Textures/m156_head_color.tga",
                "sha256": "0587c3c7f811b31c5f4f022afbe64ab099339af76ed28e56ffbc19e780232962",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_03/Textures/m156_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Male_03/Textures/m156_pistol_color.tga",
                "sha256": "2e0b09d0c0fda8d43a7993de1f25ab42d4c4e028d69f47fa8f08e235d0386f3e",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_03/Textures/m156_pistol_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Male_03/Textures/m172_body_color.tga",
                "sha256": "488be39829e8c185848879890cddd15c8cd300daca5d3bdd75a6b018e5791986",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_03/Textures/m172_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Male_03/Textures/m172_equipment_color.tga",
                "sha256": "61f3e08608bf7ede62aacad96483dad966ba8a752099d454b190145c9fac4eb0",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_03/Textures/m172_equipment_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Male_03/Textures/m172_head_color.tga",
                "sha256": "5db4aa876d79a12e7dd95808c3d1f2a5b42aa4eed36cf7f293f5062a3f495ce0",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_03/Textures/m172_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Male_03/Textures/m172_pistol_color.tga",
                "sha256": "2e0b09d0c0fda8d43a7993de1f25ab42d4c4e028d69f47fa8f08e235d0386f3e",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_03/Textures/m172_pistol_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Police_Male_03/Police_Male_03.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_police_male_04",
        "source": {
            "path": "Assets/Avatars/Professions/Police_Male_04/Export/Police_Male_04_facial.fbx",
            "sha256": "09fba3a35b6bcf2c19f99e6845d10b6bb1c1f4843c26cffc4fa53e472b1d9b3e",
            "urls": _urls("Assets/Avatars/Professions/Police_Male_04/Export/Police_Male_04_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Police_Male_04/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Police_Male_04/Textures/m173_body_color.tga",
                "sha256": "383d6bfb22008868dbb8db9f793ac02e7846a7a1d78a234faae4dab37ec2ba28",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_04/Textures/m173_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Male_04/Textures/m173_equipment_color.tga",
                "sha256": "eb3a5bb8d7fb685a0927ca14daded969c155d4ac66c7d42a42d44c6d04a03345",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_04/Textures/m173_equipment_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Male_04/Textures/m173_head_color.tga",
                "sha256": "0a9f5665dc1509f71e5c2a97ce5fe10bbf7e01e8fa8e49511cce08f1ff8a9504",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_04/Textures/m173_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Male_04/Textures/m173_pistol_color.tga",
                "sha256": "9f5cab3e52648dde83fff3ca85befcd79b4a1dfa1bfe776498a3fa4e07819b20",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_04/Textures/m173_pistol_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Police_Male_04/Police_Male_04.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_police_male_05",
        "source": {
            "path": "Assets/Avatars/Professions/Police_Male_05/Export/Police_Male_05_facial.fbx",
            "sha256": "d66328a7806d51db9de341a9da76d62ececafbfff28f7c117ea5884c40c72bac",
            "urls": _urls("Assets/Avatars/Professions/Police_Male_05/Export/Police_Male_05_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Police_Male_05/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Police_Male_05/Textures/m169_body_color.tga",
                "sha256": "6498be59e097871aa522c69367aa100a82ab55beb6c3759f1761127a8b6ca1d9",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_05/Textures/m169_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Male_05/Textures/m169_head_color.tga",
                "sha256": "6ce6d5c627bd441aeb403295b9b62a1a62323b330dc2e2bd72977ebab068f847",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_05/Textures/m169_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Police_Male_05/Police_Male_05.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_police_male_06",
        "source": {
            "path": "Assets/Avatars/Professions/Police_Male_06/Export/Police_Male_06_facial.fbx",
            "sha256": "c473e2d3cda1658f8459b1affc9d0107659ad23eccbc8e8d236c28b97f84e163",
            "urls": _urls("Assets/Avatars/Professions/Police_Male_06/Export/Police_Male_06_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Police_Male_06/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Police_Male_06/Textures/m175_body_color.tga",
                "sha256": "68d926f5f6914b781dca86de09a95bedbb87fb07531adaca6a84a8b30f55ab7a",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_06/Textures/m175_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Male_06/Textures/m175_head_color.tga",
                "sha256": "9f03f3f9ff63b0f315634061d35d92dd2d984a770da69e128cdcadf7db3d0dc4",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_06/Textures/m175_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Police_Male_06/Police_Male_06.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_police_male_07",
        "source": {
            "path": "Assets/Avatars/Professions/Police_Male_07/Export/Police_Male_07_facial.fbx",
            "sha256": "4c8931184ed2f8e60867bd42ed90bd5f6d8bb153516e011a0378049b4faad694",
            "urls": _urls("Assets/Avatars/Professions/Police_Male_07/Export/Police_Male_07_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Police_Male_07/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Police_Male_07/Textures/m176_body_color.tga",
                "sha256": "0e9b705050e1e028abe8c102532d712f5a80c387cb5eebd07f2b02bf52f7a6f2",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_07/Textures/m176_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Police_Male_07/Textures/m176_head_color.tga",
                "sha256": "82ba173500c4f08be2283dee0cf72d8c92f4c82d93e02d5665ad2e7397b1352b",
                "urls": _urls("Assets/Avatars/Professions/Police_Male_07/Textures/m176_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Police_Male_07/Police_Male_07.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_security_female_01",
        "source": {
            "path": "Assets/Avatars/Professions/Security_Female_01/Export/Security_Female_01_facial.fbx",
            "sha256": "e2a90c11899d07f42168fa0dd02ec911d2622707a1662f333745d6ec6a59b693",
            "urls": _urls("Assets/Avatars/Professions/Security_Female_01/Export/Security_Female_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Security_Female_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Security_Female_01/Textures/f170_body_color.tga",
                "sha256": "e957d79f2f398815773dc16b6be10f3cddec953db6db405b5b9db4068d864d17",
                "urls": _urls("Assets/Avatars/Professions/Security_Female_01/Textures/f170_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Security_Female_01/Textures/f170_hat_color.tga",
                "sha256": "a63971b1abb565d5c009a2e601217e493bb9501f56439e60468ef532fec0020d",
                "urls": _urls("Assets/Avatars/Professions/Security_Female_01/Textures/f170_hat_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Security_Female_01/Textures/f170_head_color.tga",
                "sha256": "beed938304a690ffc2528253e8f374feeb8a516b7841a61b92651104cc867df2",
                "urls": _urls("Assets/Avatars/Professions/Security_Female_01/Textures/f170_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Security_Female_01/Textures/f170_pistol_color.tga",
                "sha256": "2e0b09d0c0fda8d43a7993de1f25ab42d4c4e028d69f47fa8f08e235d0386f3e",
                "urls": _urls("Assets/Avatars/Professions/Security_Female_01/Textures/f170_pistol_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Security_Female_01/Security_Female_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_security_male_01",
        "source": {
            "path": "Assets/Avatars/Professions/Security_Male_01/Export/Security_Male_01_facial.fbx",
            "sha256": "adfed3cf7631831c45b9703a6da198076c93aa21ade62305d803bc78a3d8e433",
            "urls": _urls("Assets/Avatars/Professions/Security_Male_01/Export/Security_Male_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Security_Male_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Security_Male_01/Textures/m171_body_color.tga",
                "sha256": "aeaef5cf2f9a6ee27d7738cc822b4f366d1764c24640a819288263777af3e72d",
                "urls": _urls("Assets/Avatars/Professions/Security_Male_01/Textures/m171_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Security_Male_01/Textures/m171_equipment_color.tga",
                "sha256": "069c323e20382a405b17884ea187997a52e4711df856d9a21c019955848d885e",
                "urls": _urls("Assets/Avatars/Professions/Security_Male_01/Textures/m171_equipment_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Security_Male_01/Textures/m171_head_color.tga",
                "sha256": "f1e2485d58b14302d3a7bb9fd0587e8d0d2301458a6ca569c99a89c0426802e0",
                "urls": _urls("Assets/Avatars/Professions/Security_Male_01/Textures/m171_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Security_Male_01/Security_Male_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_sports_female_01",
        "source": {
            "path": "Assets/Avatars/Professions/Sports_Female_01/Export/Sports_Female_01_facial.fbx",
            "sha256": "5f320277a562c6f68411329216b19e41329b175846b004c5cee8cb8df332b4c9",
            "urls": _urls("Assets/Avatars/Professions/Sports_Female_01/Export/Sports_Female_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Sports_Female_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Sports_Female_01/Textures/f021_body_color.tga",
                "sha256": "eeeb2aca844eac397d7b132796fe16608cc21a6df43a81482f1b6300eaf4c140",
                "urls": _urls("Assets/Avatars/Professions/Sports_Female_01/Textures/f021_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Sports_Female_01/Textures/f021_head_color.tga",
                "sha256": "cf0b85248e09c2782d1ab52e5b0a38581e3620cda6d7dfdb7a69b3cd69c6656f",
                "urls": _urls("Assets/Avatars/Professions/Sports_Female_01/Textures/f021_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Sports_Female_01/Sports_Female_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_sports_female_02",
        "source": {
            "path": "Assets/Avatars/Professions/Sports_Female_02/Export/Sports_Female_02_facial.fbx",
            "sha256": "fd210811a60683342573b75a51bcd4e152ae023bab073bc78c70286c88863aa5",
            "urls": _urls("Assets/Avatars/Professions/Sports_Female_02/Export/Sports_Female_02_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Sports_Female_02/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Sports_Female_02/Textures/f013_body_color.tga",
                "sha256": "d1d1dc4329a9cde21dc3692cc5865f7875f29acf70bf242dbe8c949e9be512c9",
                "urls": _urls("Assets/Avatars/Professions/Sports_Female_02/Textures/f013_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Sports_Female_02/Textures/f013_head_color.tga",
                "sha256": "192d496753a7e6de81aea9fa804b140d64e5d8276e296ea39978632d7aa0dd3e",
                "urls": _urls("Assets/Avatars/Professions/Sports_Female_02/Textures/f013_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Sports_Female_02/Textures/f013_opacity_color.tga",
                "sha256": "c193db582c2fd9fd7bb4a402c87adaa7cfaa3ebd74d586cba785faa0ea350bd2",
                "urls": _urls("Assets/Avatars/Professions/Sports_Female_02/Textures/f013_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Sports_Female_02/Sports_Female_02.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_sports_male_01",
        "source": {
            "path": "Assets/Avatars/Professions/Sports_Male_01/Export/Sports_Male_01_facial.fbx",
            "sha256": "b0e262262fef3d4fee50189ec34ec1bc73e053c42d65fca81cf0c3674742de06",
            "urls": _urls("Assets/Avatars/Professions/Sports_Male_01/Export/Sports_Male_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Sports_Male_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Sports_Male_01/Textures/m021_body_color.tga",
                "sha256": "339b846c274d2b8cb5d717ddd3cbc18a9623cc3f4fd8aa7430232c57376feb72",
                "urls": _urls("Assets/Avatars/Professions/Sports_Male_01/Textures/m021_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Sports_Male_01/Textures/m021_head_color.tga",
                "sha256": "8edb8b17ddcc2da63ae9531da3f6dccbe75dcfe26519b79faa4110c0c84e1664",
                "urls": _urls("Assets/Avatars/Professions/Sports_Male_01/Textures/m021_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Sports_Male_01/Sports_Male_01.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_sports_male_02",
        "source": {
            "path": "Assets/Avatars/Professions/Sports_Male_02/Export/Sports_Male_02_facial.fbx",
            "sha256": "793cf4c3903744920169454c16392e1dd2675094459e19ca5fa970ba4692339e",
            "urls": _urls("Assets/Avatars/Professions/Sports_Male_02/Export/Sports_Male_02_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Sports_Male_02/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Sports_Male_02/Textures/m301_body_color.tga",
                "sha256": "30c476ad54d334e54cdc976e818de9d44c5a6dc7a8d542011a9da301a2fde45c",
                "urls": _urls("Assets/Avatars/Professions/Sports_Male_02/Textures/m301_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Sports_Male_02/Textures/m301_head_color.tga",
                "sha256": "85d9282454b3f9ed510a2664d3f851c24d4962c5b4af5942bb5413c6685047a3",
                "urls": _urls("Assets/Avatars/Professions/Sports_Male_02/Textures/m301_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Sports_Male_02/Sports_Male_02.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_sports_male_03",
        "source": {
            "path": "Assets/Avatars/Professions/Sports_Male_03/Export/Sports_Male_03_facial.fbx",
            "sha256": "da941165dc49c1ef21f31af0a35e9b66cc22ae764683ee80da2aa27573cf2328",
            "urls": _urls("Assets/Avatars/Professions/Sports_Male_03/Export/Sports_Male_03_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Sports_Male_03/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Sports_Male_03/Textures/m300_body_color.tga",
                "sha256": "b92582003fc0f5001839f24e65e6019e4b0c09056bb3109f5eb354fc9f290bd4",
                "urls": _urls("Assets/Avatars/Professions/Sports_Male_03/Textures/m300_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Sports_Male_03/Textures/m300_head_color.tga",
                "sha256": "2d9e1f79b5652fb3c090321443d8ab4863c9e6fefa6a992f61a8b733bb87c8bd",
                "urls": _urls("Assets/Avatars/Professions/Sports_Male_03/Textures/m300_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Sports_Male_03/Textures/m300_opacity_color.tga",
                "sha256": "acb5050e03e5dcbdddd90297598e3a7c260c4b0dee85d06a7468a364625059a2",
                "urls": _urls("Assets/Avatars/Professions/Sports_Male_03/Textures/m300_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Sports_Male_03/Sports_Male_03.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_sports_male_04",
        "source": {
            "path": "Assets/Avatars/Professions/Sports_Male_04/Export/Sports_Male_04_facial.fbx",
            "sha256": "3a52f4423aed8e8039b1cbd34f2fdfa808b7790c5130a34f555f1eb40f638ef1",
            "urls": _urls("Assets/Avatars/Professions/Sports_Male_04/Export/Sports_Male_04_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Sports_Male_04/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Sports_Male_04/Textures/m026_body_color.tga",
                "sha256": "18450cf17ca22c11dcadac16bb27a546a264b8d17a70721b58e311cd23e7d04c",
                "urls": _urls("Assets/Avatars/Professions/Sports_Male_04/Textures/m026_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Sports_Male_04/Textures/m026_head_color.tga",
                "sha256": "2c46317dbf7c1f746b3d13ed51bef2c1e04241896ab6ce44390d17b3c8199d4f",
                "urls": _urls("Assets/Avatars/Professions/Sports_Male_04/Textures/m026_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Sports_Male_04/Sports_Male_04.usdc")],
        "sparsify": True,
    },
    {
        "name": "rocketbox_wood_male_01",
        "source": {
            "path": "Assets/Avatars/Professions/Wood_Male_01/Export/Wood_Male_01_facial.fbx",
            "sha256": "6d73e4e109c136b56c5305bf8c8a9023ae1c1c1ff1e7682c96ca25bbff442b33",
            "urls": _urls("Assets/Avatars/Professions/Wood_Male_01/Export/Wood_Male_01_facial.fbx"),
        },
        "license": {
            "urls": _urls("LICENSE.md"),
            "to": "assets/rocketbox/Wood_Male_01/LICENSE.md",
        },
        "textures": [
            {
                "path": "Assets/Avatars/Professions/Wood_Male_01/Textures/m110_body_color.tga",
                "sha256": "40dae9f97393da399ed58cc8b1eb08c7a5130709a349a723641f8413319d8183",
                "urls": _urls("Assets/Avatars/Professions/Wood_Male_01/Textures/m110_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Professions/Wood_Male_01/Textures/m110_head_color.tga",
                "sha256": "76a0ac7757ff6fa6336d95f8c18493814e8cb21a6c261947f46998c1357c2b40",
                "urls": _urls("Assets/Avatars/Professions/Wood_Male_01/Textures/m110_head_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Wood_Male_01/Wood_Male_01.usdc")],
        "sparsify": True,
    },
]
