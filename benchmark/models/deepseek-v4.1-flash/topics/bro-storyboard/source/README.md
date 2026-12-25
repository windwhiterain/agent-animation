# deepseek-v4.1-flash / bro-storyboard

Task: Recreate the four-panel storyboard (the attached image) as one continuous character animation clip. Two distinct characters, 甲 (A) and 乙 (B), play these beats in order: (1) 甲乙相见，互相招手 — A and B meet and wave to each other; (2) 甲乙击掌，擦肩而过 — they high-five and brush past each other shoulder to shoulder; (3) 乙趁势把甲拽住 — B takes the chance and grabs/pulls A back by the arm; (4) 乙将手搭在甲的肩上 — B puts a hand on A's shoulder. No default character is configured: choose two distinct character assets yourself from the character assets under assets/ (see assets/CASTING.md and assets/casting-sheet.png; examples/HumanFemale.walk.usdc is also available), import and merge both in one graph, and reference whichever assets you use. Both characters must be visible in the rendered clip. Keep the four beats clearly readable in the default fixed camera.

Put the model-authored source here, including `graph.json` for the default recipe.
Edit `build.json` when the answer uses another program. The output must be
`{work}/animation.usdc`. Do not hand-edit generated videos or result manifests.
