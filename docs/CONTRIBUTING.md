# Contributing / branch flow

- `production` and `development` are protected: changes only via pull request.
- Work on `PW_<TYPE>/<thing>` branches cut from `development`: `PW_FT` feature, `PW_BF` bugfix, `PW_DOC` docs, `PW_CH` chore, `PW_RF` refactor, `PW_TS` tests.
- PR `PW_*` → `development`. `production` is updated only by a PR from `development`.
- CI (`rust`) and `promote-guard` must pass.
