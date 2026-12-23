## Routines (R1, DB2)

nav-routines = Routines
routines-title = Routines
routines-create = Create
routines-new = New
routines-tab-own = Mine
routines-tab-assigned = Assigned
routines-tab-saved = Saved
routines-own = Your routines
routines-assigned = From your professionals
routines-saved = Saved from a link
routines-own-empty = Routines you create or duplicate show up here.
routines-assigned-empty = Routines your trainer sends you show up here once you add them.
routines-saved-empty = Routines you save from someone's link show up here.
routines-active = Active · week { $week }
routines-next-day = Next up: { $letter }
routines-start-day = Start { $day }
routines-empty-title = No routines yet
routines-empty-body = A routine plans your days: exercises in order with their sets, reps and rest, so each session starts ready.
routines-starter = See a routine to start with
routines-add = Add
routines-add-scratch = From scratch
routines-add-scratch-detail = Your days and exercises
routines-add-link = From a link or QR
routines-add-link-detail = Someone shared one with you
routines-add-import = Import file
routines-add-import-detail = Strong, Hevy or CSV
routines-add-starter = To start with
routines-add-starter-detail = Built from your goal
routines-add-note = Import a CSV from Strong, Hevy or a spreadsheet: every exercise is reviewed before saving. Someone's QR code opens Myos from your phone's camera. Nothing of your history or body travels with a routine.
routines-deliveries = Waiting for you
routines-deliveries-offline = Offline: routines your professionals sent will show up when you're back online.
routines-delivery-from = Sent by your professional
routines-delivery-accept = Add
routines-delivery-dismiss = Dismiss
routines-pick-title = Pick a routine
routines-pick-body = Choose one on the left to edit it, or create a new one.
routine-origin-own = Created by you
routine-origin-pro = From your professional
routine-origin-follows = Following its updates
routine-origin-saved = Saved from a link
routine-subtitle = { $origin } · { $days ->
    [one] { $days } day
   *[other] { $days } days
}
routine-unreadable = This routine can't be opened
routine-action-edit = Edit
routine-action-duplicate = Duplicate
routine-action-rename = Rename
routine-action-share = Share
routine-action-delete = Delete
routine-copy-name = { $name } (copy)
routine-duplicated = Routine duplicated
routine-delete-title = Delete this routine?
routine-delete-body = “{ $name }” goes away from your routines. Sessions you logged with it stay in your history.
routine-sets = { $count ->
    [one] { $count } set
   *[other] { $count } sets
}
routine-rir = RIR { $value }
routine-rpe = RPE { $value }
routine-rest-min = { $minutes } min
routine-rest-sec = { $seconds } s
routine-day-letter = Day { $letter }
routine-day-chip = { $letter } · { $name }

## Routine editor (R2)

routine-edit-title = Edit routine
routine-new-title = New routine
routine-name = Name
routine-name-hint = Push / Pull / Legs
routine-name-error = Give the routine a name.
routine-name-long = The name is too long.
routine-no-days = Add at least one day.
routine-add-day = Day
routine-day-edit = Edit the day
routine-day-empty = This day has no exercises yet.
routine-day-name-long = The day's name is too long.
routine-day-name = Day name
routine-day-name-hint = Pull
routine-day-exercises = { $count ->
    [one] { $count } exercise
   *[other] { $count } exercises
}
routine-remove-day = Remove the day
routine-add-exercise = Add exercise
routine-add-from-pane = Pick exercises on the right to add them to this day
routine-superset = Superset
routine-drag = Drag to reorder
routine-progression = Progression
routine-progression-none = No automatic progression: you adjust the loads.
routine-progression-double = +{ $step } once you reach the top of the range in every set.
routine-progression-linear = +{ $step } every session.
routine-progression-effort = The load follows the effort target.
routine-impact = Estimated impact · day { $day }
routine-impact-sets = { $sets } sets
routine-impact-estimate = ≈ estimate
routine-impact-empty = Add exercises to see which muscles this day trains.
routine-saved = Routine saved
routine-discard-title = Discard your changes?
routine-discard-body = What you changed in this routine since it was last saved will be lost.
routine-discard = Discard
routine-keep-editing = Keep editing
routine-exercises = Exercises
routine-exercises-pick = Choose or create a routine to add exercises to it.
routine-item-gone = This exercise is no longer in the routine
routine-item-sets = Sets
routine-item-sets-unit = sets
routine-item-reps-min = Reps from
routine-item-reps-max = up to
routine-item-rest = Rest
routine-item-rest-none = none
routine-item-rest-unit = min:s
routine-effort = Effort target
routine-effort-none = None
routine-effort-rir = RIR
routine-effort-rpe = RPE
routine-progression-kind-none = None
routine-progression-kind-double = Double
routine-progression-kind-linear = Load
routine-progression-kind-effort = Effort
routine-item-note = Note
routine-item-note-hint = Pause at the bottom, neutral grip…
routine-item-note-long = The note is too long.
routine-move-up = Move up
routine-move-down = Move down
routine-group = Superset with the next one
routine-ungroup = Split the superset
routine-remove-exercise = Remove from the day

## Opening a routine link

routine-link-title = Open a routine link
routine-link-subtitle = Paste the link someone sent you.
routine-link-field = Link
routine-link-hint = https://…/r/…
routine-link-invalid = That doesn't look like a routine link.
routine-link-qr = For a QR code, point your phone's camera at it: the link opens Myos.
routine-link-open = Open
link-routine-see = See my routines

## Sharing (R5)

share-title = Share routine
share-gone-body = It may have been deleted on another device.
share-sign-in-title = Sign in to share
share-sign-in-body = Links are answered by your account, so they work even with this device off.
share-offline = Offline: the link works once this device syncs.
share-explain = Create a link: it shows as a QR code too. Anyone with it can save the routine.
share-what = What they get
share-mode-copy = A copy
share-mode-copy-body = They edit it as they like; your changes don't reach them.
share-mode-follow = Follow your routine
share-mode-follow-body = They get your updates (ideal for trainers).
share-loads = Include my loads
share-privacy = Your history and your body are never shared. You can turn the link off.
share-create = Create link
share-qr-name = QR code of the link
share-qr-caption = Scan it with the camera or with Myos.
share-copy = Copy
share-copied = Link copied
share-created-copy = Shown only now: save it or send it. Whoever opens it gets a copy.
share-created-follow = Shown only now: save it or send it. Whoever opens it follows your updates.
share-send = Share link
share-another = Create another link
share-links = Links created
share-created-on = Created { $date }
share-status-active = Active
share-status-revoked = Turned off
share-status-expired = Expired
share-uses = { $uses ->
    [one] Used by { $uses } account
   *[other] Used by { $uses } accounts
}
share-uses-of = { $uses } of { $max } uses
share-uses-loading = Counting uses…
share-uses-offline = Uses show when you're online.
share-uses-failed = Uses can't be read now.
share-limit-title = Limit
share-limit-none = No limit
share-limit = { $max ->
    [one] { $max } use
   *[other] { $max } uses
}
share-revoke = Turn off
share-revoke-title = Turn off this link?
share-revoke-body = It stops working for anyone who hasn't opened it. Routines already saved stay with them.

## Live session and summary with a routine

live-target = Target: { $targets }
summary-routine-day = { $day }
summary-routine-sets = { $done } of { $planned } sets
routine-weekdays-none = No fixed weekdays: the days follow in order.
routine-weekdays-some = Marked on your week; on another day the next one in order comes up.
routine-col-exercise = Exercise
routine-col-sets = Sets
routine-col-reps = Reps
routine-col-effort = Effort
routine-col-rest = Rest
routines-add-import-desk = Import CSV (Strong, Hevy)
exercise-add-to-routine = Add to routine
exercise-add-to-routine-subtitle = { $name } goes at the end of the day you choose, 3 × 8–12.
exercise-add-to-routine-none-title = No routine of yours yet
exercise-add-to-routine-none-body = Routines from a professional or followed from a link change only when their author changes them.
exercise-add-to-routine-new = New routine with this exercise
exercise-added-to-routine = Added to { $day } of { $routine }.
