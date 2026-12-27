# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## 0.13.0 (2026-12-27)

### New Features

 - <csr-id-c0a1d7bb03a52b04a2ce6cf91eb0d4e05ba6b464/> expose positioned-cluster rich text query
 - <csr-id-fcb4b9154b41101d58cf24f107fd8657757ff5f4/> support continuation-aware block ellipsis
 - <csr-id-cb4e226c8918815a4986001b1ae85ac7d6e0202b/> expose ellipsis geometry to rendering and queries
 - <csr-id-4451286b38e56982d599b1c7142c7762e7557af6/> apply ellipsis offsets and truncate target lines
 - <csr-id-d847381fd5aaaca7b628daba031445854864ae7c/> add ellipsis configuration and measurement

### Bug Fixes

 - <csr-id-5e3dcf5fa9dd4b08303cf50280fff53b3f9da486/> respect max_height when selecting visible lines

### Performance

 - <csr-id-a85a79184291c592f8bc24e8c20dff1fa8ae4a1e/> avoid reshaping over-budget ellipsis prefixes

### Style

 - <csr-id-ef489ce1a1323d1d16312b05505f535980fd0ccd/> format ellipsis implementation and tests

### Commit Statistics

<csr-read-only-do-not-edit/>

 - 8 commits contributed to the release over the course of 1 calendar day.
 - 6 days passed between releases.
 - 8 commits were understood as [conventional](https://www.conventionalcommits.org).
 - 0 issues like '(#ID)' were seen in commit messages

### Commit Details

<csr-read-only-do-not-edit/>

<details><summary>view details</summary>

 * **Uncategorized**
    - Expose positioned-cluster rich text query ([`c0a1d7b`](https://github.com/tiqian-cjk/tiqian-rs/commit/c0a1d7bb03a52b04a2ce6cf91eb0d4e05ba6b464))
    - Support continuation-aware block ellipsis ([`fcb4b91`](https://github.com/tiqian-cjk/tiqian-rs/commit/fcb4b9154b41101d58cf24f107fd8657757ff5f4))
    - Format ellipsis implementation and tests ([`ef489ce`](https://github.com/tiqian-cjk/tiqian-rs/commit/ef489ce1a1323d1d16312b05505f535980fd0ccd))
    - Avoid reshaping over-budget ellipsis prefixes ([`a85a791`](https://github.com/tiqian-cjk/tiqian-rs/commit/a85a79184291c592f8bc24e8c20dff1fa8ae4a1e))
    - Expose ellipsis geometry to rendering and queries ([`cb4e226`](https://github.com/tiqian-cjk/tiqian-rs/commit/cb4e226c8918815a4986001b1ae85ac7d6e0202b))
    - Apply ellipsis offsets and truncate target lines ([`4451286`](https://github.com/tiqian-cjk/tiqian-rs/commit/4451286b38e56982d599b1c7142c7762e7557af6))
    - Add ellipsis configuration and measurement ([`d847381`](https://github.com/tiqian-cjk/tiqian-rs/commit/d847381fd5aaaca7b628daba031445854864ae7c))
    - Respect max_height when selecting visible lines ([`5e3dcf5`](https://github.com/tiqian-cjk/tiqian-rs/commit/5e3dcf5fa9dd4b08303cf50280fff53b3f9da486))
</details>

## 0.12.0 (2026-12-21)

### Chore

 - <csr-id-d2965f64944d5da85ed5f19e6911d78f729d6dfe/> format & clippy
 - <csr-id-57a0571614d7178d48f4959d8198d8282053a34b/> format

### New Features

 - <csr-id-9e7b4d5d35cae3380e0a45dbb6d409e14e48c840/> add reusable layout result buffers
 - <csr-id-c11bae2d4645f294ff92d4b84bae8797fcca110b/> expose Generation bump for state synchronization
 - <csr-id-bcd58205f6bee03710551112fc41865247180f57/> provide caret geometry for empty paragraphs
 - <csr-id-06ec3e2409836a3f5dc5b16b553dee5bacc9a97e/> add editable rich document demo and plain editor mode
 - <csr-id-7db06601b7d5521d6e886c1e336e322771388e56/> add PlainEditor and IME preedit support
 - <csr-id-acad94d7865128d7102bbcf5e1dd978dbe5108f5/> add cursor and selection model
 - <csr-id-83ea178b5ff80cd417f0b3d5067d8478619ed253/> add interaction index and text boundary cache

### Bug Fixes

 - <csr-id-ffed5263e67fa0da05b50a8057330b91f6e16601/> address review findings in geometry and editor
 - <csr-id-89d6abaa6862846f7fb51b04c67e04c584fcebff/> unify selection and caret geometry with explicit line breaks

### Performance

 - <csr-id-bfc0988bffd56eff40745df124885e2a8d75cbb0/> reduce short-lived vector allocations
   Reserve capacity for small buffers and use SmallVec for short arrays.

### Commit Statistics

<csr-read-only-do-not-edit/>

 - 12 commits contributed to the release over the course of 1 calendar day.
 - 4 days passed between releases.
 - 12 commits were understood as [conventional](https://www.conventionalcommits.org).
 - 0 issues like '(#ID)' were seen in commit messages

### Commit Details

<csr-read-only-do-not-edit/>

<details><summary>view details</summary>

 * **Uncategorized**
    - Add reusable layout result buffers ([`9e7b4d5`](https://github.com/tiqian-cjk/tiqian-rs/commit/9e7b4d5d35cae3380e0a45dbb6d409e14e48c840))
    - Expose Generation bump for state synchronization ([`c11bae2`](https://github.com/tiqian-cjk/tiqian-rs/commit/c11bae2d4645f294ff92d4b84bae8797fcca110b))
    - Provide caret geometry for empty paragraphs ([`bcd5820`](https://github.com/tiqian-cjk/tiqian-rs/commit/bcd58205f6bee03710551112fc41865247180f57))
    - Format & clippy ([`d2965f6`](https://github.com/tiqian-cjk/tiqian-rs/commit/d2965f64944d5da85ed5f19e6911d78f729d6dfe))
    - Add editable rich document demo and plain editor mode ([`06ec3e2`](https://github.com/tiqian-cjk/tiqian-rs/commit/06ec3e2409836a3f5dc5b16b553dee5bacc9a97e))
    - Address review findings in geometry and editor ([`ffed526`](https://github.com/tiqian-cjk/tiqian-rs/commit/ffed5263e67fa0da05b50a8057330b91f6e16601))
    - Add PlainEditor and IME preedit support ([`7db0660`](https://github.com/tiqian-cjk/tiqian-rs/commit/7db06601b7d5521d6e886c1e336e322771388e56))
    - Add cursor and selection model ([`acad94d`](https://github.com/tiqian-cjk/tiqian-rs/commit/acad94d7865128d7102bbcf5e1dd978dbe5108f5))
    - Add interaction index and text boundary cache ([`83ea178`](https://github.com/tiqian-cjk/tiqian-rs/commit/83ea178b5ff80cd417f0b3d5067d8478619ed253))
    - Unify selection and caret geometry with explicit line breaks ([`89d6aba`](https://github.com/tiqian-cjk/tiqian-rs/commit/89d6abaa6862846f7fb51b04c67e04c584fcebff))
    - Format ([`57a0571`](https://github.com/tiqian-cjk/tiqian-rs/commit/57a0571614d7178d48f4959d8198d8282053a34b))
    - Reduce short-lived vector allocations ([`bfc0988`](https://github.com/tiqian-cjk/tiqian-rs/commit/bfc0988bffd56eff40745df124885e2a8d75cbb0))
</details>

## 0.11.0 (2026-12-17)

### Chore

 - <csr-id-826173aa49b1f7d7f0710ca4e8165b69d965689c/> drop ICU metadata constants and update data provenance

### New Features

 - <csr-id-0b14a7aa443a9fb6e9b5fbfe5fe6dda3998cb221/> derive script tags from source text
 - <csr-id-40671ad5872c33950f33ec8ef0d3b70cd6e9e0a7/> apply UAX #14 boundaries to paragraph breaking and line repair
 - <csr-id-f816c09c7edf6d4d1011f53ff4454a0eb7f35043/> analyze Unicode 18 source boundaries with UAX #14
 - <csr-id-d4ad871834a4ea9c1b4d8bcb0ac2b4178420138e/> use Unicode 18 ideographic and word properties
 - <csr-id-22bcfc19e77b4727546e463dd2989bef8dbc5cd8/> implement Unicode 18 grapheme segmentation

### Bug Fixes

 - <csr-id-1da2b02b2f33cd34fddce51511e6baef6d16afaf/> preserve grapheme boundaries and remove repeated token scans

### New Features (BREAKING)

 - <csr-id-e03c28abde1c62ae189b4b5d54372bbb2d696574/> classify WesternText and shape words by script

### Commit Statistics

<csr-read-only-do-not-edit/>

 - 8 commits contributed to the release.
 - 9 days passed between releases.
 - 8 commits were understood as [conventional](https://www.conventionalcommits.org).
 - 0 issues like '(#ID)' were seen in commit messages

### Commit Details

<csr-read-only-do-not-edit/>

<details><summary>view details</summary>

 * **Uncategorized**
    - Drop ICU metadata constants and update data provenance ([`826173a`](https://github.com/tiqian-cjk/tiqian-rs/commit/826173aa49b1f7d7f0710ca4e8165b69d965689c))
    - Derive script tags from source text ([`0b14a7a`](https://github.com/tiqian-cjk/tiqian-rs/commit/0b14a7aa443a9fb6e9b5fbfe5fe6dda3998cb221))
    - Preserve grapheme boundaries and remove repeated token scans ([`1da2b02`](https://github.com/tiqian-cjk/tiqian-rs/commit/1da2b02b2f33cd34fddce51511e6baef6d16afaf))
    - Apply UAX #14 boundaries to paragraph breaking and line repair ([`40671ad`](https://github.com/tiqian-cjk/tiqian-rs/commit/40671ad5872c33950f33ec8ef0d3b70cd6e9e0a7))
    - Analyze Unicode 18 source boundaries with UAX #14 ([`f816c09`](https://github.com/tiqian-cjk/tiqian-rs/commit/f816c09c7edf6d4d1011f53ff4454a0eb7f35043))
    - Classify WesternText and shape words by script ([`e03c28a`](https://github.com/tiqian-cjk/tiqian-rs/commit/e03c28abde1c62ae189b4b5d54372bbb2d696574))
    - Use Unicode 18 ideographic and word properties ([`d4ad871`](https://github.com/tiqian-cjk/tiqian-rs/commit/d4ad871834a4ea9c1b4d8bcb0ac2b4178420138e))
    - Implement Unicode 18 grapheme segmentation ([`22bcfc1`](https://github.com/tiqian-cjk/tiqian-rs/commit/22bcfc19e77b4727546e463dd2989bef8dbc5cd8))
</details>

## 0.10.0 (2026-12-08)

### Performance

 - <csr-id-9bbbb2c4c91539a2d0d014a03166ba04f47a1421/> batch contiguous CJK shaping and preserve per-character fallback
 - <csr-id-248d9f31ef2ad4965377031620da664088e39d73/> cache shaping plans and reduce hot-path allocations
 - <csr-id-6d81c9bf5b03a0445fdc53d727775a4f9bcbfe15/> cache font shaping and skip infinite-width syllable shaping
 - <csr-id-a5af378742bfe09519ad4689cb1ab9df5090c568/> reuse shaped prep and reduce layout allocations
 - <csr-id-3116b5462123fbed1a5da952cf4b2f93ce5dab5d/> cache layout stages and reduce measurement allocations
 - <csr-id-905efffa25b9ce3d328576c3de261e18b60350dc/> reduce paragraph layout hot-path allocations
 - <csr-id-33ebee35b59e863f536ea288802ca30bef71d3d2/> reuse Bopomofo shapes across relayouts
 - <csr-id-fc0271deafddde5e201d4e9879ca901d260944d3/> skip decoration geometry preparation when unused
 - <csr-id-f612fd2007727086dad24fed9c01a8d816219267/> reuse paragraph preparation across relayouts

### Style

 - <csr-id-2fc1542a8a01c24f31267ae87bf4464fea2eb896/> address Clippy warnings and simplify Rust idioms
 - <csr-id-38e600f8e907977ffa8b7abd043a411d24fbf724/> remove redundant borrows in layout prep
 - <csr-id-3ceb0433b295cb77d1d4ba312a7e268630cfb4f4/> apply Rust formatting

### Commit Statistics

<csr-read-only-do-not-edit/>

 - 12 commits contributed to the release.
 - 42 days passed between releases.
 - 12 commits were understood as [conventional](https://www.conventionalcommits.org).
 - 0 issues like '(#ID)' were seen in commit messages

### Commit Details

<csr-read-only-do-not-edit/>

<details><summary>view details</summary>

 * **Uncategorized**
    - Batch contiguous CJK shaping and preserve per-character fallback ([`9bbbb2c`](https://github.com/tiqian-cjk/tiqian-rs/commit/9bbbb2c4c91539a2d0d014a03166ba04f47a1421))
    - Cache shaping plans and reduce hot-path allocations ([`248d9f3`](https://github.com/tiqian-cjk/tiqian-rs/commit/248d9f31ef2ad4965377031620da664088e39d73))
    - Cache font shaping and skip infinite-width syllable shaping ([`6d81c9b`](https://github.com/tiqian-cjk/tiqian-rs/commit/6d81c9bf5b03a0445fdc53d727775a4f9bcbfe15))
    - Reuse shaped prep and reduce layout allocations ([`a5af378`](https://github.com/tiqian-cjk/tiqian-rs/commit/a5af378742bfe09519ad4689cb1ab9df5090c568))
    - Cache layout stages and reduce measurement allocations ([`3116b54`](https://github.com/tiqian-cjk/tiqian-rs/commit/3116b5462123fbed1a5da952cf4b2f93ce5dab5d))
    - Reduce paragraph layout hot-path allocations ([`905efff`](https://github.com/tiqian-cjk/tiqian-rs/commit/905efffa25b9ce3d328576c3de261e18b60350dc))
    - Address Clippy warnings and simplify Rust idioms ([`2fc1542`](https://github.com/tiqian-cjk/tiqian-rs/commit/2fc1542a8a01c24f31267ae87bf4464fea2eb896))
    - Remove redundant borrows in layout prep ([`38e600f`](https://github.com/tiqian-cjk/tiqian-rs/commit/38e600f8e907977ffa8b7abd043a411d24fbf724))
    - Apply Rust formatting ([`3ceb043`](https://github.com/tiqian-cjk/tiqian-rs/commit/3ceb0433b295cb77d1d4ba312a7e268630cfb4f4))
    - Reuse Bopomofo shapes across relayouts ([`33ebee3`](https://github.com/tiqian-cjk/tiqian-rs/commit/33ebee35b59e863f536ea288802ca30bef71d3d2))
    - Skip decoration geometry preparation when unused ([`fc0271d`](https://github.com/tiqian-cjk/tiqian-rs/commit/fc0271deafddde5e201d4e9879ca901d260944d3))
    - Reuse paragraph preparation across relayouts ([`f612fd2`](https://github.com/tiqian-cjk/tiqian-rs/commit/f612fd2007727086dad24fed9c01a8d816219267))
</details>

## 0.9.0 (2026-10-27)

Release as minor version.

## v0.8.1 (2026-10-27)

### Chore

 - <csr-id-62befbce014f945ba6ecf6a11d939222e5b164f2/> fix clippy
 - <csr-id-aac95011d6b6d6d539857eb0389a5233cea349a2/> format

### Performance

 - <csr-id-844a4e365050e020f56adb744637dcac08d66c92/> gate upstream diagnostic payloads behind debug-info

### Commit Statistics

<csr-read-only-do-not-edit/>

 - 3 commits contributed to the release.
 - 3 commits were understood as [conventional](https://www.conventionalcommits.org).
 - 0 issues like '(#ID)' were seen in commit messages

### Commit Details

<csr-read-only-do-not-edit/>

<details><summary>view details</summary>

 * **Uncategorized**
    - Gate upstream diagnostic payloads behind debug-info ([`844a4e3`](https://github.com/tiqian-cjk/tiqian-rs/commit/844a4e365050e020f56adb744637dcac08d66c92))
    - Fix clippy ([`62befbc`](https://github.com/tiqian-cjk/tiqian-rs/commit/62befbce014f945ba6ecf6a11d939222e5b164f2))
    - Format ([`aac9501`](https://github.com/tiqian-cjk/tiqian-rs/commit/aac95011d6b6d6d539857eb0389a5233cea349a2))
</details>

## v0.8.0 (2026-10-27)

### New Features

 - <csr-id-d5556944a246e1b8f9aa49b315bb1751edc01cce/> add no-std support with composable features

### Commit Statistics

<csr-read-only-do-not-edit/>

 - 1 commit contributed to the release.
 - 1 day passed between releases.
 - 1 commit was understood as [conventional](https://www.conventionalcommits.org).
 - 0 issues like '(#ID)' were seen in commit messages

### Commit Details

<csr-read-only-do-not-edit/>

<details><summary>view details</summary>

 * **Uncategorized**
    - Add no-std support with composable features ([`d555694`](https://github.com/tiqian-cjk/tiqian-rs/commit/d5556944a246e1b8f9aa49b315bb1751edc01cce))
</details>

## v0.7.0 (2026-10-26)

### New Features

 - <csr-id-5e90140dcdc273a1246803c54805342662e98330/> add configurable whitespace handling and tab-aware layout

### Bug Fixes

 - <csr-id-11787868be960da2bcc86a5a3c303d1e288ed22f/> update decoration test fixtures for span IDs

### Performance

 - <csr-id-797f3170fadc1631e7b5d6ecee1fa3f0eb351ed6/> replace layout debug strings with typed metadata
 - <csr-id-574abfcf1927d0b0303cea257aff7a71b8db484c/> resolve punctuation substitutions consistently in debug output
 - <csr-id-028bbdd1b77ed3e321e565a543903ff3a5dcf688/> replace layout decision strings with typed metadata
 - <csr-id-d91a206a83747317fc1f2110a457bb742606e138/> use typed metadata for inline object stretch kinds
 - <csr-id-54e8b5e24de7719a01ddb7de5459f669e51291f3/> replace repair reason strings with typed metadata
 - <csr-id-b1f83cdb97a5d4b34322fac7cc3ef733cf579d75/> share shaping results and avoid duplicating cached data
 - <csr-id-adebc9f01cb1f07cef7331d15693aa00a0711f6b/> use typed layout decisions and reuse shaping substitutions
 - <csr-id-5fbccc95c0feb8be8fbd64c77daaf21bec5e6205/> replace layout debug strings with typed decision metadata
 - <csr-id-8720060c62bbed09ea86f960db833c5789962aea/> avoid unnecessary allocations in layout decision metadata and shaping

### Refactor

 - <csr-id-99cc9260e80a2c8bc692124a51e22c1a4cdcaf2e/> separate runtime layout data from debug metadata

### Commit Statistics

<csr-read-only-do-not-edit/>

 - 13 commits contributed to the release over the course of 29 calendar days.
 - 31 days passed between releases.
 - 12 commits were understood as [conventional](https://www.conventionalcommits.org).
 - 0 issues like '(#ID)' were seen in commit messages

### Commit Details

<csr-read-only-do-not-edit/>

<details><summary>view details</summary>

 * **Uncategorized**
    - Update folder structures ([`aa68ef6`](https://github.com/tiqian-cjk/tiqian-rs/commit/aa68ef6022a85924b3c0cec8c48c0cc9ca646701))
    - Separate runtime layout data from debug metadata ([`99cc926`](https://github.com/tiqian-cjk/tiqian-rs/commit/99cc9260e80a2c8bc692124a51e22c1a4cdcaf2e))
    - Replace layout debug strings with typed metadata ([`797f317`](https://github.com/tiqian-cjk/tiqian-rs/commit/797f3170fadc1631e7b5d6ecee1fa3f0eb351ed6))
    - Resolve punctuation substitutions consistently in debug output ([`574abfc`](https://github.com/tiqian-cjk/tiqian-rs/commit/574abfcf1927d0b0303cea257aff7a71b8db484c))
    - Replace layout decision strings with typed metadata ([`028bbdd`](https://github.com/tiqian-cjk/tiqian-rs/commit/028bbdd1b77ed3e321e565a543903ff3a5dcf688))
    - Use typed metadata for inline object stretch kinds ([`d91a206`](https://github.com/tiqian-cjk/tiqian-rs/commit/d91a206a83747317fc1f2110a457bb742606e138))
    - Replace repair reason strings with typed metadata ([`54e8b5e`](https://github.com/tiqian-cjk/tiqian-rs/commit/54e8b5e24de7719a01ddb7de5459f669e51291f3))
    - Share shaping results and avoid duplicating cached data ([`b1f83cd`](https://github.com/tiqian-cjk/tiqian-rs/commit/b1f83cdb97a5d4b34322fac7cc3ef733cf579d75))
    - Use typed layout decisions and reuse shaping substitutions ([`adebc9f`](https://github.com/tiqian-cjk/tiqian-rs/commit/adebc9f01cb1f07cef7331d15693aa00a0711f6b))
    - Replace layout debug strings with typed decision metadata ([`5fbccc9`](https://github.com/tiqian-cjk/tiqian-rs/commit/5fbccc95c0feb8be8fbd64c77daaf21bec5e6205))
    - Avoid unnecessary allocations in layout decision metadata and shaping ([`8720060`](https://github.com/tiqian-cjk/tiqian-rs/commit/8720060c62bbed09ea86f960db833c5789962aea))
    - Add configurable whitespace handling and tab-aware layout ([`5e90140`](https://github.com/tiqian-cjk/tiqian-rs/commit/5e90140dcdc273a1246803c54805342662e98330))
    - Update decoration test fixtures for span IDs ([`1178786`](https://github.com/tiqian-cjk/tiqian-rs/commit/11787868be960da2bcc86a5a3c303d1e288ed22f))
</details>

## v0.6.0 (2026-09-25)

### New Features

 - <csr-id-13c6c53f2fd5233c62b17a2ac4d8edf43b5fff60/> add authored range IDs and cluster geometry queries

### Commit Statistics

<csr-read-only-do-not-edit/>

 - 1 commit contributed to the release.
 - 3 days passed between releases.
 - 1 commit was understood as [conventional](https://www.conventionalcommits.org).
 - 0 issues like '(#ID)' were seen in commit messages

### Commit Details

<csr-read-only-do-not-edit/>

<details><summary>view details</summary>

 * **Uncategorized**
    - Add authored range IDs and cluster geometry queries ([`13c6c53`](https://github.com/tiqian-cjk/tiqian-rs/commit/13c6c53f2fd5233c62b17a2ac4d8edf43b5fff60))
</details>

## v0.5.0 (2026-09-22)

<csr-id-083573754b0e3f1c9d297e977cf865143c8eda1d/>

### New Features

 - <csr-id-87063ff1ac4bef2792966517527c9e4ceb25f0e6/> add IDs to rich-text links and inline objects

### Commit Statistics

<csr-read-only-do-not-edit/>

 - 2 commits contributed to the release.
 - 1 day passed between releases.
 - 2 commits were understood as [conventional](https://www.conventionalcommits.org).
 - 0 issues like '(#ID)' were seen in commit messages

### Commit Details

<csr-read-only-do-not-edit/>

<details><summary>view details</summary>

 * **Uncategorized**
    - Format ([`0835737`](https://github.com/tiqian-cjk/tiqian-rs/commit/083573754b0e3f1c9d297e977cf865143c8eda1d))
    - Add IDs to rich-text links and inline objects ([`87063ff`](https://github.com/tiqian-cjk/tiqian-rs/commit/87063ff1ac4bef2792966517527c9e4ceb25f0e6))
</details>

## v0.4.0 (2026-09-21)

### New Features

 - <csr-id-390f9e4c8fd391209727dc6ca9c00708c10daf03/> add font synthesis strategy and final face identity

### Commit Statistics

<csr-read-only-do-not-edit/>

 - 1 commit contributed to the release.
 - 2 days passed between releases.
 - 1 commit was understood as [conventional](https://www.conventionalcommits.org).
 - 0 issues like '(#ID)' were seen in commit messages

### Commit Details

<csr-read-only-do-not-edit/>

<details><summary>view details</summary>

 * **Uncategorized**
    - Add font synthesis strategy and final face identity ([`390f9e4`](https://github.com/tiqian-cjk/tiqian-rs/commit/390f9e4c8fd391209727dc6ca9c00708c10daf03))
</details>

## v0.3.0 (2026-09-19)

<csr-id-bdc815816f06ef003a9d8677bcd95dce034c580a/>
<csr-id-d93271648ffab558ed70ba5fc00db59705171a34/>
<csr-id-48d1dbe3d1ec8811c0015aa27e33fea05095c900/>
<csr-id-bd4542a9b72c1f46329281e1bfbbeafcbb22f914/>

### New Features

 - <csr-id-9f5b131e283e7034c6bc2e93b5ae5dc08e9e6902/> remove unused prepared paragraph JSON API

### Bug Fixes

 - <csr-id-f142077c1c2f78c2d28c4c550596bf4d448fe8c7/> handle inconsistent internal state without panicking
 - <csr-id-bf519bcfaace0773fa31743b91f790a17311cddd/> handle invalid geometry inputs with safe fallbacks
 - <csr-id-58fc6455539f5627801fded0559386058d78010b/> handle misaligned layout metadata with safe fallbacks
 - <csr-id-b881e29885c7c8cc4d0c00f920a22159b79ca1c9/> tolerate invalid layout and font evidence without panicking
 - <csr-id-8b4760a3da25ba65ba141cac6e222e0b2c9af19b/> normalize invalid glue bounds without panicking
 - <csr-id-b2cc3b07131c92dfc4ce3b744bd01f82801588e4/> normalize invalid inline object stretch inputs without panicking
 - <csr-id-e9ff83dafd94175f3e96a494ae5df8de87c2e93d/> normalize invalid font variation inputs without panicking
 - <csr-id-9ad61d5f7a83f3c2214038eea57c8aa152232811/> normalize invalid geometry inputs without panicking
 - <csr-id-19cdb19ed53c3e01ff8dcb34f131c04ab0cff15a/> ignore paragraph configuration updates after text is appended
 - <csr-id-5efcf4e372f99ac0bdfc0f5aa0716dbfa8b1f8d0/> handle invalid layout input gracefully

### Commit Statistics

<csr-read-only-do-not-edit/>

 - 15 commits contributed to the release.
 - 2 days passed between releases.
 - 15 commits were understood as [conventional](https://www.conventionalcommits.org).
 - 0 issues like '(#ID)' were seen in commit messages

### Commit Details

<csr-read-only-do-not-edit/>

<details><summary>view details</summary>

 * **Uncategorized**
    - Remove unused prepared paragraph JSON API ([`9f5b131`](https://github.com/tiqian-cjk/tiqian-rs/commit/9f5b131e283e7034c6bc2e93b5ae5dc08e9e6902))
    - Move unimplemented text shaper to test helper ([`bdc8158`](https://github.com/tiqian-cjk/tiqian-rs/commit/bdc815816f06ef003a9d8677bcd95dce034c580a))
    - Handle inconsistent internal state without panicking ([`f142077`](https://github.com/tiqian-cjk/tiqian-rs/commit/f142077c1c2f78c2d28c4c550596bf4d448fe8c7))
    - Use char-based Unicode classification APIs ([`d932716`](https://github.com/tiqian-cjk/tiqian-rs/commit/d93271648ffab558ed70ba5fc00db59705171a34))
    - Handle invalid geometry inputs with safe fallbacks ([`bf519bc`](https://github.com/tiqian-cjk/tiqian-rs/commit/bf519bcfaace0773fa31743b91f790a17311cddd))
    - Handle misaligned layout metadata with safe fallbacks ([`58fc645`](https://github.com/tiqian-cjk/tiqian-rs/commit/58fc6455539f5627801fded0559386058d78010b))
    - Tolerate invalid layout and font evidence without panicking ([`b881e29`](https://github.com/tiqian-cjk/tiqian-rs/commit/b881e29885c7c8cc4d0c00f920a22159b79ca1c9))
    - Scope mimalloc to example binaries ([`48d1dbe`](https://github.com/tiqian-cjk/tiqian-rs/commit/48d1dbe3d1ec8811c0015aa27e33fea05095c900))
    - Require layout traits to be thread-safe ([`bd4542a`](https://github.com/tiqian-cjk/tiqian-rs/commit/bd4542a9b72c1f46329281e1bfbbeafcbb22f914))
    - Normalize invalid glue bounds without panicking ([`8b4760a`](https://github.com/tiqian-cjk/tiqian-rs/commit/8b4760a3da25ba65ba141cac6e222e0b2c9af19b))
    - Normalize invalid inline object stretch inputs without panicking ([`b2cc3b0`](https://github.com/tiqian-cjk/tiqian-rs/commit/b2cc3b07131c92dfc4ce3b744bd01f82801588e4))
    - Normalize invalid font variation inputs without panicking ([`e9ff83d`](https://github.com/tiqian-cjk/tiqian-rs/commit/e9ff83dafd94175f3e96a494ae5df8de87c2e93d))
    - Normalize invalid geometry inputs without panicking ([`9ad61d5`](https://github.com/tiqian-cjk/tiqian-rs/commit/9ad61d5f7a83f3c2214038eea57c8aa152232811))
    - Ignore paragraph configuration updates after text is appended ([`19cdb19`](https://github.com/tiqian-cjk/tiqian-rs/commit/19cdb19ed53c3e01ff8dcb34f131c04ab0cff15a))
    - Handle invalid layout input gracefully ([`5efcf4e`](https://github.com/tiqian-cjk/tiqian-rs/commit/5efcf4e372f99ac0bdfc0f5aa0716dbfa8b1f8d0))
</details>

## v0.2.0 (2026-09-17)

<csr-id-29fd8374983c26d351698e519b783cb37d5ecc30/>
<csr-id-211969777a0b417293afd604336fa704e15d5790/>
<csr-id-403648fc60e7d37deefdbad05e00779964a5d9fd/>
<csr-id-2024b725fc82bb3c5b69a3b7bd887120501a1794/>
<csr-id-56631b631edffa529fca00d39b3f21da54cf5aab/>
<csr-id-cec61ff6bb49e5235e2defe622c6b79163453279/>
<csr-id-a6c40095c360e57d41c6d560ab8147bfb4fd368d/>
<csr-id-dd82894507083d684d1ac1f86d5d1c3b12dbd3ff/>
<csr-id-6f8631f8175d66f65f3b6df549d8e198aec12605/>
<csr-id-8300137b8d2a92518a0196935f7ce9b096fbdaf1/>
<csr-id-933891078b7e6c21fb9585d170a2a124d39c56b6/>
<csr-id-c4b4c88b50582c0e641b1663d43e112a19e8f7fb/>
<csr-id-e6b297272991c8a28a030adfc6686310efd31d4f/>
<csr-id-4acc4e032783417fdfe46b0039778fb128f759bb/>
<csr-id-02d95fbd3afd82e9ffda379cd279c767e84e472d/>
<csr-id-26cd353ce45b102aa1780aad695d3ccac33a790a/>
<csr-id-b42acc56e171d61bb74b8d293219ce6596c4482e/>
<csr-id-14c093beb10389b6468910c56f48b86616c0ab46/>
<csr-id-abde2acfa6afb1f3cd82d5597a1f917813e02039/>
<csr-id-301de9b33ced0b6ea2279f9a94e18a3156c3892e/>
<csr-id-a3e572b55b4dbde8afa77faff249ed9a98f79a9c/>
<csr-id-1a1099c1bdc24dbc98da2c5945ba44a6475fc288/>
<csr-id-14f9e8d0fc6efdd475ec34d0486dfa62f7b3588b/>
<csr-id-25c6139eeef72a9c54bb2ee080427804ad4deac7/>
<csr-id-fe36609907245d8a4693684c9c5c9301fbe62f7c/>
<csr-id-e468356a2c3e70940cf71039ca60fba0b7e14966/>
<csr-id-920a1d4ba5ceb9a68635987ccc5823e0c4b38d17/>
<csr-id-ca08d0942880f1110af749382ef5f1f9b0a15c89/>
<csr-id-06855beb2d11127d7fe517df81664450cf7d2a6f/>
<csr-id-246b2146954697e2612b4dccac78e91d138b6d13/>
<csr-id-df0d2a10c23d13747ed04e441c7195e0fa810e94/>
<csr-id-9f7aed70c462202a23d321008ef294cd60d570a1/>
<csr-id-e65278e7a82867516462f2594861c6495583fdf5/>
<csr-id-d834015446d3c16c6c9342dd493b669052354be9/>
<csr-id-46b89c6c8b4b8587377d359be26f65694acc2deb/>
<csr-id-0d53353c97bb6fd7e092f49e1c1d944d3aa0659f/>
<csr-id-95317310630489ce22332e7260f4f1dc2068551a/>
<csr-id-b8ed5d75c646053f7aad0fdf3ca2af4c96586736/>
<csr-id-569d5fb463944e408908dbbc090e53da50c20f70/>
<csr-id-fbed5db7adc04e0f3170ef372a679ea8a7ac3ab5/>

### New Features

 - <csr-id-0fb6f2048d5f00282a8705110d0f6ad79c743b61/> add layout replay index and paint geometry utilities
 - <csr-id-09399bd8ae02cbd861a743cda82de5980329b1a6/> add layered rich-text paint helpers
 - <csr-id-153c6ef4cb939055c6ab174c09abce19c11b739a/> support layered rich-text spans and semantic markers
 - <csr-id-e9ece62bd89073f5d124bf4a2b8e16e9c20a5288/> expose paragraph builder API and migrate demo content
 - <csr-id-d7e1869f0ab94fdfc80564d9565455bb7ca5d018/> add shaping diagnostics to prepared paragraph JSON
 - <csr-id-0ab1bef222e5cc75f9d1aa45f3bec648fc943745/> add optional render evidence to prepared paragraph JSON
 - <csr-id-997569a35d895a19221ac645bc236662235cbdd3/> resolve dash and ellipsis roles from script context
 - <csr-id-64643e1e4e9a24633e58567cdca0657efdd63f46/> support configurable collection implementations
 - <csr-id-7888614dab606dd8b4106b5965e5c8946f65df2d/> add Unicode emoji sequence role promotion

### Bug Fixes

 - <csr-id-b6ef5c1a6a25591fe9139cfa2f029999294559ca/> generate inline boxes for padded rich text
 - <csr-id-a15254964a91a6cbd5af8b93e478a84f6a095bac/> apply technical breaking rules to inline code
 - <csr-id-fa3afcd87d9bb1858154eceb557dd1a1115ce6a3/> emit rich text spans for technical scopes
 - <csr-id-08ee841c924968e4087a07814815f1fb522939c2/> stabilize hanging suffix assertion output
 - <csr-id-120443c19a7ae8ca5ed98b307ab8f3dadbfd1359/> deduplicate paragraph layout preparation
 - <csr-id-227cf682a4f2a462e41d55a5ec2ad4c9a27bc54e/> ignore attached point marks with empty source text
 - <csr-id-0c22a9e21d950fe394d64f092e851371dc71b7e0/> reprocess lines after partial kinsoku push-in
 - <csr-id-de4d0e0779f611cd9613c7a8dab11b53a3db8d03/> remove quotes from punctuation class handling
 - <csr-id-4e211184f94d0f204fb09ebcb5ec84134baf83f8/> classify digit-bound quotes and Latin text correctly
 - <csr-id-c4b09e5407034b22d431876223b5a9e61ee73f53/> handle NaN surplus in compression
 - <csr-id-be17584a4fc4702d6171f95701a8acb2ed7ed399/> exclude fullwidth characters from word-internal quote pairs
 - <csr-id-ad2bc23e69868ff0e607fa82d12b88e066dad642/> exclude numeric boundaries from word-internal quote pairs
 - <csr-id-b2f47772af52f8d14deff4fbdefd1676021533cf/> classify non-CJK word-internal quote pairs as Latin text

### Performance

 - <csr-id-520e73561cfd9c88b5586a5d9c067e563a05d3b0/> eliminate repeated progressive tier boundary scans
 - <csr-id-6de2b5762d2a638cf248c8e5bb6bd53b02bb3ad0/> accelerate Lookahead boundary counting with a prefix index
 - <csr-id-aa6d3c868735906eba6816d19661fa989819fc30/> combine progressive density scans and add benchmarks
 - <csr-id-74cded266795900b6ad17ba6f0be891b4d2c6730/> combine hyphen break scans and add benchmark
 - <csr-id-0f5e8e5072e9b4d8c87491a0aa469c54f4af5ed1/> reuse positioned geometry when building replay index
 - <csr-id-f9aa4b2924b33b217755500929faa5395e3179fc/> store metric decision indices instead of cloning
 - <csr-id-fce01fab11d7ba285ee5217be4761d7a476e8049/> reduce layout allocations and add repeatable benchmark
 - <csr-id-7a8492f6bbd64cfafac6e2e59d6fa2af01268d52/> use mimalloc as the global allocator
 - <csr-id-a499bcf337bccc48c2b2d7dd047b1efce3e64f0d/> reuse shared Text views for sliced ranges
 - <csr-id-47b511d767f7e19c9fbddff1b652d57965b3fb35/> optimize UTF-16 indexing and ASCII font classification

### Commit Statistics

<csr-read-only-do-not-edit/>

 - 52 commits contributed to the release over the course of 20 calendar days.
 - 20 days passed between releases.
 - 49 commits were understood as [conventional](https://www.conventionalcommits.org).
 - 0 issues like '(#ID)' were seen in commit messages

### Commit Details

<csr-read-only-do-not-edit/>

<details><summary>view details</summary>

 * **Uncategorized**
    - Require explicit font backends for paragraph layout engines ([`c4b4c88`](https://github.com/tiqian-cjk/tiqian-rs/commit/c4b4c88b50582c0e641b1663d43e112a19e8f7fb))
    - Unify font resolution, shaping, and metrics behind backend ([`02d95fb`](https://github.com/tiqian-cjk/tiqian-rs/commit/02d95fbd3afd82e9ffda379cd279c767e84e472d))
    - Eliminate repeated progressive tier boundary scans ([`520e735`](https://github.com/tiqian-cjk/tiqian-rs/commit/520e73561cfd9c88b5586a5d9c067e563a05d3b0))
    - Accelerate Lookahead boundary counting with a prefix index ([`6de2b57`](https://github.com/tiqian-cjk/tiqian-rs/commit/6de2b5762d2a638cf248c8e5bb6bd53b02bb3ad0))
    - Combine progressive density scans and add benchmarks ([`aa6d3c8`](https://github.com/tiqian-cjk/tiqian-rs/commit/aa6d3c868735906eba6816d19661fa989819fc30))
    - Combine hyphen break scans and add benchmark ([`74cded2`](https://github.com/tiqian-cjk/tiqian-rs/commit/74cded266795900b6ad17ba6f0be891b4d2c6730))
    - Reuse positioned geometry when building replay index ([`0f5e8e5`](https://github.com/tiqian-cjk/tiqian-rs/commit/0f5e8e5072e9b4d8c87491a0aa469c54f4af5ed1))
    - Add layout replay index and paint geometry utilities ([`0fb6f20`](https://github.com/tiqian-cjk/tiqian-rs/commit/0fb6f2048d5f00282a8705110d0f6ad79c743b61))
    - Store metric decision indices instead of cloning ([`f9aa4b2`](https://github.com/tiqian-cjk/tiqian-rs/commit/f9aa4b2924b33b217755500929faa5395e3179fc))
    - Reduce layout allocations and add repeatable benchmark ([`fce01fa`](https://github.com/tiqian-cjk/tiqian-rs/commit/fce01fab11d7ba285ee5217be4761d7a476e8049))
    - Merge pull request #2 from tiqian-cjk/refactor/unified-rich-text-model ([`3334b28`](https://github.com/tiqian-cjk/tiqian-rs/commit/3334b287c2f749e8dd09090b402322adbfdca7fc))
    - Unify rich-text data with layout input ([`b42acc5`](https://github.com/tiqian-cjk/tiqian-rs/commit/b42acc56e171d61bb74b8d293219ce6596c4482e))
    - Add layered rich-text paint helpers ([`09399bd`](https://github.com/tiqian-cjk/tiqian-rs/commit/09399bd8ae02cbd861a743cda82de5980329b1a6))
    - Support layered rich-text spans and semantic markers ([`153c6ef`](https://github.com/tiqian-cjk/tiqian-rs/commit/153c6ef4cb939055c6ab174c09abce19c11b739a))
    - Generate inline boxes for padded rich text ([`b6ef5c1`](https://github.com/tiqian-cjk/tiqian-rs/commit/b6ef5c1a6a25591fe9139cfa2f029999294559ca))
    - Apply technical breaking rules to inline code ([`a152549`](https://github.com/tiqian-cjk/tiqian-rs/commit/a15254964a91a6cbd5af8b93e478a84f6a095bac))
    - Emit rich text spans for technical scopes ([`fa3afcd`](https://github.com/tiqian-cjk/tiqian-rs/commit/fa3afcd87d9bb1858154eceb557dd1a1115ce6a3))
    - Expose paragraph builder API and migrate demo content ([`e9ece62`](https://github.com/tiqian-cjk/tiqian-rs/commit/e9ece62bd89073f5d124bf4a2b8e16e9c20a5288))
    - Merge pull request #1 from tiqian-cjk/refactor/unicode_scalar_value ([`9f4e04c`](https://github.com/tiqian-cjk/tiqian-rs/commit/9f4e04cc07ed8f03ef5a8ce52db2dbbac7d58927))
    - Fix tests ([`06855be`](https://github.com/tiqian-cjk/tiqian-rs/commit/06855beb2d11127d7fe517df81664450cf7d2a6f))
    - Migrate source coordinates from UTF-16 to Unicode scalars ([`14c093b`](https://github.com/tiqian-cjk/tiqian-rs/commit/14c093beb10389b6468910c56f48b86616c0ab46))
    - Stabilize hanging suffix assertion output ([`08ee841`](https://github.com/tiqian-cjk/tiqian-rs/commit/08ee841c924968e4087a07814815f1fb522939c2))
    - Pass borrowed data to justification requests ([`abde2ac`](https://github.com/tiqian-cjk/tiqian-rs/commit/abde2acfa6afb1f3cd82d5597a1f917813e02039))
    - Deduplicate paragraph layout preparation ([`120443c`](https://github.com/tiqian-cjk/tiqian-rs/commit/120443c19a7ae8ca5ed98b307ab8f3dadbfd1359))
    - Index unbreakable ranges and cluster lookups ([`301de9b`](https://github.com/tiqian-cjk/tiqian-rs/commit/301de9b33ced0b6ea2279f9a94e18a3156c3892e))
    - Expand layout, shaping, and font backend coverage ([`d834015`](https://github.com/tiqian-cjk/tiqian-rs/commit/d834015446d3c16c6c9342dd493b669052354be9))
    - Ignore attached point marks with empty source text ([`227cf68`](https://github.com/tiqian-cjk/tiqian-rs/commit/227cf682a4f2a462e41d55a5ec2ad4c9a27bc54e))
    - Reprocess lines after partial kinsoku push-in ([`0c22a9e`](https://github.com/tiqian-cjk/tiqian-rs/commit/0c22a9e21d950fe394d64f092e851371dc71b7e0))
    - Expand coverage for layout, CLREQ, font, Unicode, and linebreak behavior ([`0d53353`](https://github.com/tiqian-cjk/tiqian-rs/commit/0d53353c97bb6fd7e092f49e1c1d944d3aa0659f))
    - Add shaping diagnostics to prepared paragraph JSON ([`d7e1869`](https://github.com/tiqian-cjk/tiqian-rs/commit/d7e1869f0ab94fdfc80564d9565455bb7ca5d018))
    - Remove quotes from punctuation class handling ([`de4d0e0`](https://github.com/tiqian-cjk/tiqian-rs/commit/de4d0e0779f611cd9613c7a8dab11b53a3db8d03))
    - Add optional render evidence to prepared paragraph JSON ([`0ab1bef`](https://github.com/tiqian-cjk/tiqian-rs/commit/0ab1bef222e5cc75f9d1aa45f3bec648fc943745))
    - Classify digit-bound quotes and Latin text correctly ([`4e21118`](https://github.com/tiqian-cjk/tiqian-rs/commit/4e211184f94d0f204fb09ebcb5ec84134baf83f8))
    - Resolve dash and ellipsis roles from script context ([`997569a`](https://github.com/tiqian-cjk/tiqian-rs/commit/997569a35d895a19221ac645bc236662235cbdd3))
    - Handle NaN surplus in compression ([`c4b09e5`](https://github.com/tiqian-cjk/tiqian-rs/commit/c4b09e5407034b22d431876223b5a9e61ee73f53))
    - Exclude fullwidth characters from word-internal quote pairs ([`be17584`](https://github.com/tiqian-cjk/tiqian-rs/commit/be17584a4fc4702d6171f95701a8acb2ed7ed399))
    - Exclude numeric boundaries from word-internal quote pairs ([`ad2bc23`](https://github.com/tiqian-cjk/tiqian-rs/commit/ad2bc23e69868ff0e607fa82d12b88e066dad642))
    - Classify non-CJK word-internal quote pairs as Latin text ([`b2f4777`](https://github.com/tiqian-cjk/tiqian-rs/commit/b2f47772af52f8d14deff4fbdefd1676021533cf))
    - Rename files ([`ef434ca`](https://github.com/tiqian-cjk/tiqian-rs/commit/ef434ca5ff2380e9cde7bebc6508fac2feb711ac))
    - Adjust folder structure ([`2119697`](https://github.com/tiqian-cjk/tiqian-rs/commit/211969777a0b417293afd604336fa704e15d5790))
    - Move fixture-layout-dump to example ([`403648f`](https://github.com/tiqian-cjk/tiqian-rs/commit/403648fc60e7d37deefdbad05e00779964a5d9fd))
    - Use mimalloc as the global allocator ([`7a8492f`](https://github.com/tiqian-cjk/tiqian-rs/commit/7a8492f6bbd64cfafac6e2e59d6fa2af01268d52))
    - Use shared collection type aliases ([`a3e572b`](https://github.com/tiqian-cjk/tiqian-rs/commit/a3e572b55b4dbde8afa77faff249ed9a98f79a9c))
    - Support configurable collection implementations ([`64643e1`](https://github.com/tiqian-cjk/tiqian-rs/commit/64643e1e4e9a24633e58567cdca0657efdd63f46))
    - Reuse shared Text views for sliced ranges ([`a499bcf`](https://github.com/tiqian-cjk/tiqian-rs/commit/a499bcf337bccc48c2b2d7dd047b1efce3e64f0d))
    - Reuse boundary scanning helper and cached text length ([`1a1099c`](https://github.com/tiqian-cjk/tiqian-rs/commit/1a1099c1bdc24dbc98da2c5945ba44a6475fc288))
    - Optimize UTF-16 indexing and ASCII font classification ([`47b511d`](https://github.com/tiqian-cjk/tiqian-rs/commit/47b511d767f7e19c9fbddff1b652d57965b3fb35))
    - Introduce UTF-16-optimized `Text` implemention ([`14f9e8d`](https://github.com/tiqian-cjk/tiqian-rs/commit/14f9e8d0fc6efdd475ec34d0486dfa62f7b3588b))
    - Clippy ([`56631b6`](https://github.com/tiqian-cjk/tiqian-rs/commit/56631b631edffa529fca00d39b3f21da54cf5aab))
    - Format ([`cec61ff`](https://github.com/tiqian-cjk/tiqian-rs/commit/cec61ff6bb49e5235e2defe622c6b79163453279))
    - Replace generated Unicode tables with ICU properties ([`25c6139`](https://github.com/tiqian-cjk/tiqian-rs/commit/25c6139eeef72a9c54bb2ee080427804ad4deac7))
    - Add Unicode emoji sequence role promotion ([`7888614`](https://github.com/tiqian-cjk/tiqian-rs/commit/7888614dab606dd8b4106b5965e5c8946f65df2d))
</details>

## v0.1.0 (2026-08-28)

<csr-id-a94b09a38ae71ff52da8d64b9e6e7e15d5b66da8/>
<csr-id-205b80fd6c796bf3ca8b3fdddf7fbb0e5d7b8c3c/>
<csr-id-a1d715e4341898cfdfeef276ab6a96f240482f33/>
<csr-id-5caba540355d4d5741a298db54d6dceb24c5185f/>
<csr-id-89f9c0a7a7109a1e3b7b03f983913cd258eab81c/>
<csr-id-3a862f5b8616dca69939a8bb8774e7b6259c3298/>

### New Features

 - <csr-id-e66101202aafced6c9f65f270c1fe39b9080adae/> add fixture verification tooling
 - <csr-id-560ceec1c4cbd0816d9290b2cec633a9a5f499dc/> initialize project

### Bug Fixes

 - <csr-id-81e9533476fe079741ad772bb33dfa88793eefe2/> preserve emoji shaping across soft boundaries
 - <csr-id-041461f2bb69f0e50936f1861752576097401a34/> classify emoji using Unicode properties
 - <csr-id-23594057159d5c45e7fc177eae5aa2307fd4896f/> preserve complex emoji graphemes during shaping
 - <csr-id-332ae2408b4929a26e44f518561383da95965f01/> preserve positive zero for empty line widths

### Commit Statistics

<csr-read-only-do-not-edit/>

 - 10 commits contributed to the release over the course of 33 calendar days.
 - 7 commits were understood as [conventional](https://www.conventionalcommits.org).
 - 0 issues like '(#ID)' were seen in commit messages

### Commit Details

<csr-read-only-do-not-edit/>

<details><summary>view details</summary>

 * **Uncategorized**
    - Porting unit tests ([`3a862f5`](https://github.com/tiqian-cjk/tiqian-rs/commit/3a862f5b8616dca69939a8bb8774e7b6259c3298))
    - Preserve emoji shaping across soft boundaries ([`81e9533`](https://github.com/tiqian-cjk/tiqian-rs/commit/81e9533476fe079741ad772bb33dfa88793eefe2))
    - Classify emoji using Unicode properties ([`041461f`](https://github.com/tiqian-cjk/tiqian-rs/commit/041461f2bb69f0e50936f1861752576097401a34))
    - Preserve complex emoji graphemes during shaping ([`2359405`](https://github.com/tiqian-cjk/tiqian-rs/commit/23594057159d5c45e7fc177eae5aa2307fd4896f))
    - Clippy ([`09753c5`](https://github.com/tiqian-cjk/tiqian-rs/commit/09753c5239a564cb637588f9ce9e1f4c69eccdf1))
    - Preserve positive zero for empty line widths ([`332ae24`](https://github.com/tiqian-cjk/tiqian-rs/commit/332ae2408b4929a26e44f518561383da95965f01))
    - Add fixture verification tooling ([`e661012`](https://github.com/tiqian-cjk/tiqian-rs/commit/e66101202aafced6c9f65f270c1fe39b9080adae))
    - Format ([`1bce8c0`](https://github.com/tiqian-cjk/tiqian-rs/commit/1bce8c06cbea168372f188be58979a2ac079d338))
    - Initial version ([`3322457`](https://github.com/tiqian-cjk/tiqian-rs/commit/3322457754d3db8a56a79acfc81b8653b1330c9e))
    - Initialize project ([`560ceec`](https://github.com/tiqian-cjk/tiqian-rs/commit/560ceec1c4cbd0816d9290b2cec633a9a5f499dc))
</details>

