# Bloom filter lab

Brief 02 from my System Design Build Plan ([docs/BRIEF.md](docs/BRIEF.md)). Language: Rust.

There is a short video of this lab at [idarshan18.com/work](https://www.idarshan18.com/work).

## Run

    make up      # build and start app + Postgres (page on localhost:8002, Postgres on 5502)
    make test    # unit and API tests
    make test-int  # integration tests (testcontainers Postgres 18)
    make dev     # run server and page on :8002 (host, release build)
    make logs    # follow the app container logs
    make down    # stop and wipe local data

## Learn

[docs/HOW-IT-WORKS.md](docs/HOW-IT-WORKS.md): how a Bloom filter works, the sizing math, this lab's code map, and an interview cheat sheet.

## What this shows

Is this username taken? One 0 bit proves it was never added, so the database is not asked. When every bit is 1 the answer is only "maybe". The page finds a real false positive, where the filter says maybe and the database says no.

## What I learned by breaking it

Not written yet. I fill this in after step 5 of [WALKTHROUGH.md](WALKTHROUGH.md).

## How this was built

I made this lab to learn the topic. I chose it and directed the work. Claude, an AI assistant, wrote the code and the docs. It is inspired by [bloom-filters-demo](https://github.com/DarshanGupta17/bloom-filters-demo).

The study notes are for me to write, not Claude: "Core rule in my own words" and the predictions in [PLAN.md](PLAN.md), and "What I learned by breaking it" above. Blank ones are still to do.

## Licence

[MIT](LICENSE). The bundled fonts and libraries in `viz/` keep their own licences, next to their files.
