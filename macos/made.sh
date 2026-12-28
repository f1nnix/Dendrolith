#!/bin/bash
# Makes the folder tests and pictures work with: repositories in repositories,
# their remotes, some history and some changes. Everything in it is invented.
#   macos/made.sh <folder>
set -eu
root=$1
rm -rf "$root"
mkdir -p "$root/remotes"
root=$(cd "$root" && pwd -P)
export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL="$root/gitconfig"
cat > "$GIT_CONFIG_GLOBAL" <<C
[user]
	name = Ada Finch
	email = ada@example.com
[init]
	defaultBranch = main
[protocol "file"]
	allow = always
[advice]
	detachedHead = false
[commit]
	gpgSign = false
C
now=$(date +%s)
who() { case $1 in
  a) export GIT_AUTHOR_NAME="Ada Finch" GIT_AUTHOR_EMAIL=ada@example.com ;;
  b) export GIT_AUTHOR_NAME="Bruno Hale" GIT_AUTHOR_EMAIL=bruno@example.com ;;
  c) export GIT_AUTHOR_NAME="Cleo Marsh" GIT_AUTHOR_EMAIL=cleo@example.com ;;
esac; }
# c <who> <hours ago> <subject> [body]
c() {
  who "$1"
  export GIT_AUTHOR_DATE="$((now - $2 * 3600)) +0000" GIT_COMMITTER_DATE="$((now - $2 * 3600)) +0000"
  git add -A
  git commit -q -m "$3" ${4:+-m "$4"}
}
start() { git init -q "$1"; cd "$1"; }
remote() { git init -q --bare "$root/remotes/$1.git"; git remote add origin "$root/remotes/$1.git"; }

# ---- soil: the innermost one
start "$root/work/soil"; remote soil
printf '# Soil\n\nWhat the ground is made of.\n' > README.md
printf 'pub struct Soil {\n    pub clay: f32,\n    pub sand: f32,\n    pub silt: f32,\n}\n' > soil.rs
c c 900 "What the ground is made of"
printf '\nimpl Soil {\n    pub fn holds_water(&self) -> bool {\n        self.clay > self.sand\n    }\n}\n' >> soil.rs
c c 700 "Clay holds water"
git push -q -u origin main

# ---- seeds: a submodule with a submodule
start "$root/work/seeds"; remote seeds
printf '# Seeds\n' > README.md
mkdir src
printf 'pub struct Seed {\n    pub name: String,\n    pub depth: f32,\n}\n' > src/seed.rs
c b 800 "Seeds have a name and a depth"
git submodule --quiet add "$root/remotes/soil.git" vendor/soil
c b 780 "Take the soil in"
printf '\nimpl Seed {\n    /// Days until it comes up.\n    pub fn days(&self, warm: bool) -> u32 {\n        if warm { 7 } else { 14 }\n    }\n}\n' >> src/seed.rs
c a 400 "Days until it comes up"
git push -q -u origin main

# ---- orchard: the parent
start "$root/work/orchard"; remote orchard
mkdir -p src docs
printf '# Orchard\n\nPlans a garden: what to plant, when to water, how much to pick.\n' > README.md
cat > src/harvest.rs <<'R'
use crate::basket::Basket;

/// What the trees gave this year.
pub struct Harvest {
    pub trees: Vec<Tree>,
    pub year: u16,
}

pub struct Tree {
    pub kind: String,
    pub apples: u32,
}

impl Harvest {
    pub fn new(year: u16) -> Harvest {
        Harvest { trees: vec![], year }
    }

    /// All apples of all trees.
    pub fn total(&self) -> u32 {
        let mut sum = 0;
        for tree in &self.trees {
            sum += tree.apples;
        }
        sum
    }

    pub fn pick(&mut self, basket: &mut Basket) {
        for tree in &mut self.trees {
            basket.put(tree.apples);
            tree.apples = 0;
        }
    }
}
R
printf 'pub struct Basket {\n    apples: u32,\n    room: u32,\n}\n\nimpl Basket {\n    pub fn put(&mut self, n: u32) {\n        self.apples += n;\n    }\n}\n' > src/basket.rs
printf '/tools/\n/target\n' > .gitignore
c a 760 "A harvest and a basket"
printf 'mod basket;\nmod harvest;\n\nfn main() {\n    println!("{}", harvest::Harvest::new(2031).total());\n}\n' > src/main.rs
c a 750 "Say how much there was"
git submodule --quiet add "$root/remotes/seeds.git" libs/seeds
git submodule --quiet update --init --recursive
c b 720 "Seeds from their own repository"
git tag v0.1
for i in 1 2 3 4 5 6 7 8 9 10 11 12; do
  printf 'Week %s: water the young trees, look for frost.\n' $i >> docs/plan.md
  c a $((700 - i * 20)) "Plan for week $i"
done
git checkout -q -b feature/frost
printf '/// Trees are covered when it gets this cold.\npub const FROST: f32 = -2.0;\n' > src/frost.rs
c c 430 "How cold is too cold"
printf '\npub fn cover(degrees: f32) -> bool {\n    degrees < FROST\n}\n' >> src/frost.rs
c c 400 "Cover the trees when it freezes" "The nights in April were colder than the plan had it.
Half a degree more would have been enough last year."
git checkout -q main
printf '\n## Weather\n\nTaken from the nearest station.\n' >> README.md
c b 410 "Where the weather comes from"
export GIT_COMMITTER_DATE="$((now - 380 * 3600)) +0000" GIT_AUTHOR_DATE="$((now - 380 * 3600)) +0000"
who a; git merge -q --no-ff -m "Merge branch 'feature/frost'" feature/frost
git tag -a v0.2 -m "Frost"
git checkout -q -b feature/ladders
printf 'pub struct Ladder {\n    pub steps: u8,\n}\n' > src/ladder.rs
c c 200 "Ladders for the tall trees"
git checkout -q main
printf '\nWatering stops two weeks before picking.\n' >> docs/plan.md
c b 120 "Stop watering before picking"
git push -q -u origin main feature/frost feature/ladders
git push -q origin --tags
# Bruno pushed one more; it isn't here yet.
git clone -q "$root/remotes/orchard.git" "$root/work/bruno"
(cd "$root/work/bruno" && printf '\nAsk before climbing.\n' >> docs/plan.md && c b 20 "Ask before climbing" && git push -q)
rm -rf "$root/work/bruno"
git fetch -q
python3 - <<'P'
s = open("src/basket.rs").read()
open("src/basket.rs", "w").write(s.replace("        self.apples += n;\n", "        self.apples = (self.apples + n).min(self.room);\n"))
P
c a 6 "A basket holds only so much"

# ---- almanac: beside the parent's files, known to nobody there
start "$root/work/orchard/tools/almanac"
printf '# Almanac\n\nMoon and tides.\n' > README.md
printf 'def moon(day):\n    """Its age in days."""\n    return day %% 29.53\n' > moon.py
c c 300 "How old the moon is"
printf '\n\ndef full(day):\n    return 14 < moon(day) < 16\n' >> moon.py
c c 90 "When it is full"

# ---- what isn't committed
cd "$root/work/orchard/libs/seeds"
git checkout -q main
git submodule --quiet foreach 'git checkout -q main'
python3 - <<'P'
s = open("src/seed.rs").read()
open("src/seed.rs", "w").write(s.replace("if warm { 7 } else { 14 }", "if warm { 6 } else { 15 }").replace("    pub depth: f32,\n", "    pub depth: f32,\n    pub row: u8,\n"))
P
cd vendor/soil
printf '\n/// Neither sand nor clay.\npub fn loam() -> Soil {\n    Soil { clay: 0.2, sand: 0.4, silt: 0.4 }\n}\n' >> soil.rs
cd "$root/work/orchard/tools/almanac"
printf '\n\ndef new(day):\n    return moon(day) < 1\n' >> moon.py
cd "$root/work/orchard"
python3 - <<'P'
s = open("src/harvest.rs").read()
s = s.replace("""        let mut sum = 0;
        for tree in &self.trees {
            sum += tree.apples;
        }
        sum
""", """        self.trees.iter().map(|tree| tree.apples).sum()
""").replace("""pub struct Tree {
""", """/// One of the old ones, or a young one.
pub struct Tree {
""")
open("src/harvest.rs", "w").write(s)
P
printf 'Week 13: pears.\n' >> docs/plan.md
printf 'pub enum Season {\n    Spring,\n    Summer,\n    Autumn,\n}\n' > src/season.rs
git add docs/plan.md
rm -rf "$root/work/seeds" "$root/work/soil"
