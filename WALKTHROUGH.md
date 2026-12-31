# Walkthrough: check I understand it

Answer these without looking at the code. Then check against the code and the running demo.

1. Search `user_000001` and note `h1`, `h2`, the seven positions and m. Add a few brand-new names, then restart only the `app` container and search `user_000001` again. Which of those values are the same as before, which are different, and why is the verdict still right?
2. Click "Hunt false positive", then click "Add" with the name it found, then search that name again. Predict what happens to `bits_set`, to the "Database records" count, and to the verdict, and explain each one.
3. Search `quiet_otter` and confirm the page says AVAILABLE. Now add that name straight into the `usernames` table with `psql`, bypassing the app. What does each of these return, and why: a search, then "Add" on the page, then a second search, then a search after restarting `app`?
