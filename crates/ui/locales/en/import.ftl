import-title = Import history
import-start-title = Bring your workouts from another app
import-start-body = A CSV export of Strong, Hevy or a spreadsheet with a date and an exercise column. Every exercise is reviewed before anything is saved.
import-start-steps = Strong: Settings · Export data. Hevy: Settings · Export & import data · Export workouts. A spreadsheet: save it as CSV.
import-pick = Choose file
import-private = The file is read on this device; nothing is sent anywhere.
import-no-picker = This device has no file picker.
import-open-failed = The file could not be opened.
import-source-strong = Strong
import-source-hevy = Hevy
import-source-generic = Spreadsheet
import-from = From { $source }
import-summary = { $workouts ->
    [one] 1 workout
   *[other] { $workouts } workouts
} · { $sets ->
    [one] 1 set
   *[other] { $sets } sets
}
import-days = { $first } to { $last }, { $year }
import-skipped = { $count ->
    [one] 1 row cannot be read and stays out
   *[other] { $count } rows cannot be read and stay out
}
import-skip-line = Line { $line }: { $why }
import-skipped-more = and { $count } more
import-skip-date = no date that can be read
import-skip-exercise = no exercise name
import-skip-value = a number that is not one
import-skip-empty = nothing logged
import-skip-not-a-set = a rest timer, not a set
import-exercises = Exercises · { $matched } of { $total } matched
import-matched = As { $exercise }
import-unmatched = Not matched: its sets stay out
import-sets = { $count ->
    [one] 1 set
   *[other] { $count } sets
}
import-confirm = { $count ->
    [one] Import 1 workout
   *[other] Import { $count } workouts
}
import-nothing = Match an exercise to import
import-duplicates-note = A workout that starts when a session already does is skipped, so nothing is counted twice.
import-done = Imported
import-done-summary = { $sessions ->
    [one] 1 session
   *[other] { $sessions } sessions
} · { $sets ->
    [one] 1 set
   *[other] { $sets } sets
}
import-done-duplicates = { $count ->
    [one] 1 workout was already here and was skipped.
   *[other] { $count } workouts were already here and were skipped.
}
import-done-unmatched = { $count ->
    [one] 1 set without a matched exercise stayed out.
   *[other] { $count } sets without a matched exercise stayed out.
}
import-done-invalid = { $count ->
    [one] 1 set with values a session cannot hold stayed out.
   *[other] { $count } sets with values a session cannot hold stayed out.
}
import-see-history = See history
import-undo = Undo import
import-undo-title = Undo this import?
import-undo-body = { $count ->
    [one] The imported session is deleted. You can import the file again later.
   *[other] The { $count } imported sessions are deleted. You can import the file again later.
}
import-undone = Import undone.
import-candidates = Myos exercises it may be
import-no-candidates = No exercise with a similar name. Search the library or leave it out.
import-search-library = Search the library
import-leave-out = Do not import this exercise
