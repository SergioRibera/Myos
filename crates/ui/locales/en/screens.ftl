## Shared actions

action-back = Back
action-cancel = Cancel
action-continue = Continue
action-done = Done
action-retry = Try again
action-save = Save
action-see = See
action-see-all = See all
action-skip = Skip
state-failed-title = Something went wrong

## Navigation

nav-today = Today
nav-map = Map
nav-progress = Progress
nav-me = Me
nav-register = Log
nav-context = Personal

## Muscles

muscle-neck = Neck
muscle-trapezius = Traps
muscle-front-deltoids = Front delts
muscle-rear-deltoids = Rear delts
muscle-lateral-deltoids = Side delts
muscle-chest = Chest
muscle-biceps = Biceps
muscle-triceps = Triceps
muscle-forearms = Forearms
muscle-abs = Abs
muscle-obliques = Obliques
muscle-upper-back = Lats
muscle-lower-back = Lower back
muscle-glutes = Glutes
muscle-abductors = Abductors
muscle-adductors = Adductors
muscle-quadriceps = Quads
muscle-hamstrings = Hamstrings
muscle-calves = Calves
muscle-soleus = Soleus

## Ranges

range-within = in range
range-none = no range yet
range-to-go = { $count ->
    [one] { $count } set to go
   *[other] { $count } sets to go
}
range-to-go-short = { $count } to go

## Goals, levels, phases, kinds

goal-hypertrophy = Build muscle
goal-hypertrophy-detail = More volume for every group
goal-strength = Get stronger
goal-strength-detail = Heavier lifts, fewer reps
goal-fat-loss = Lose fat
goal-fat-loss-detail = Keep strength, add cardio
goal-endurance = Endurance
goal-endurance-detail = Last longer, recover faster
goal-performance = Performance
goal-performance-detail = Running, swimming or a sport
goal-health = General health
goal-health-detail = Move and stay fit
goal-recomposition = Recomposition
goal-recomposition-detail = Lose fat and build muscle
goal-recomposition-guidance = Same sets as building muscle, with a small deficit: at most { $deficit } kcal a day, losing up to { $loss }% of your weight a week, and { $protein_min } to { $protein_high } g of protein per kg a day. Estimates, not a nutrition plan.
level-beginner = Beginner
level-beginner-detail = Less than a year
level-intermediate = Intermediate
level-intermediate-detail = One to three years, consistent
level-advanced = Advanced
level-advanced-detail = More than three years, solid technique
phase-calibration = calibration
phase-accumulation = build-up
phase-deload = deload
phase-intensification = intensification
phase-taper = taper
phase-maintenance = maintenance
kind-strength = Strength
kind-strength-detail = Sets, weight, effort
kind-cardio = Cardio
kind-cardio-detail = Distance, pace, heart rate
kind-calisthenics = Calisthenics
kind-calisthenics-detail = Reps, time, ballast
kind-swim = Swimming
kind-swim-detail = Meters, stroke, pace

## Equipment

equipment-barbell = Barbell
equipment-dumbbell = Dumbbells
equipment-kettlebell = Kettlebell
equipment-cable = Cables
equipment-machine = Machines
equipment-bands = Resistance bands
equipment-medicine-ball = Medicine ball
equipment-exercise-ball = Exercise ball
equipment-ez-bar = EZ bar
equipment-foam-roller = Foam roller
equipment-pull-up-bar = Pull-up bar
equipment-bench = Bench
equipment-pool = Pool
equipment-other = Other
equipment-none = No equipment

## Today

today-greeting = Hi
today-empty-body = Log a session and your week shows up here.
today-start-session = Start session
today-first-session = Start your first session
today-resume-session = Back to your session
today-last-session = Last session
today-log-past = or log something you already did
week-strip-title = Your week
week-title = Your muscle week
week-subtitle = Volume per muscle against your range
week-goal = of the goal
week-goal-sets = { $done }/{ $wanted } sets
week-goal-summary = { $done } of { $wanted } sets toward the week's minimums
week-see-map = See full map
week-day-trained = { $day }, trained
week-day-empty = { $day }, nothing logged
week-day-planned = { $day }, a day of your routine
first-map-title = Your map is empty
first-map-body = Log your first session and see which muscles light up.
first-map-import = Import history
first-map-import-note = From Apple Health or Health Connect

## Suggestions and "why?"

suggestion-deficit = { $muscle }: below your range
suggestion-excess = { $muscle }: above your range
suggestion-spike = { $muscle }: a big jump this week
suggestion-frequency-muscle = { $muscle }: how often you train it
suggestion-volume = Weekly volume
suggestion-frequency = How often you train
suggestion-imbalance = Groups out of balance
suggestion-deload = Time for a lighter week
suggestion-exercise = An exercise to try
suggestion-intensity = Loads against your plan
suggestion-newer = A newer version of Myos wrote this suggestion. Update the app to read it.
why-title = Why this suggestion?
why-open = Why this?
why-not-for-me = Doesn't apply to me
why-understood = Got it
why-gone = This suggestion was already answered.
why-disclaimer = An estimate from your log and reference ranges. It does not replace a health professional.
why-explanation-title = What we saw
why-logged-title = What you logged
why-logged = { $volume } sets this week.
why-logged-estimated = { $volume } sets this week, { $estimated } of them estimated from cardio or swimming.
why-range-title = Your range
why-range = { $min } to { $upper } sets a week for your goal.
why-basis-title = Where the rule comes from
why-basis-evidence = Meta-analyses, trials and position stands.
why-basis-derived = Myos's reading of the evidence, turned into a number.
why-basis-conventional = Common coaching practice, without a trial behind it.
why-basis-unknown = Not recorded.
why-confidence-title = How sure we are
why-confidence-high = High: the numbers behind it are complete.
why-confidence-moderate = Moderate: part of it is estimated.
why-confidence-low = Low: take it as a hint.
why-dismiss-injury = I have an injury
why-dismiss-elsewhere = I trained it elsewhere
why-dismiss-not-goal = It's not my goal
why-below-min = { $muscle } got about { $volume } sets this week. For { $goal }, studies usually see progress from around { $min } sets.
why-below-min-indirect = { $muscle } mostly works during other exercises ({ $volume } sets this week), and those count as half. A little direct work is often enough.
why-above-upper = { $muscle } got { $volume } sets, above the { $upper } that usually still adds benefit.
why-strength-above-upper = For strength, { $muscle } got { $volume } sets, more than the { $upper } that tends to help.
why-well-above-upper = { $muscle } jumped to { $volume } sets from { $previous } last week.
why-phase-above-upper = In this { $phase } phase, { $muscle } got { $volume } sets, above the { $upper } planned.
why-spike = { $muscle } got { $volume } sets, well above your usual { $average }.
why-balance = { $pair }: { $first } against { $second } sets this week.
why-quads-hamstrings = Hamstrings { $hamstrings } sets against quads { $quadriceps }: the knees take the difference.
why-left-right-volume = One side did { $percent } more than the other.
why-left-right-strength = One side lifts { $percent } more than the other.
why-session-ceiling = { $volume } sets of { $muscle } in one session: past about ten, the extra adds little.
why-strength-session-sets = { $count ->
    [one] { $count } set per session for strength is little.
   *[other] { $count } sets per session for strength is little.
}
why-strength-frequency = { $count ->
    [one] { $count } strength session this week.
   *[other] { $count } strength sessions this week.
}
why-health-frequency = { $count ->
    [one] Strength on { $count } day this week; two or more are recommended.
   *[other] Strength on { $count } days this week; two or more are recommended.
}
why-sessions-for-target = Reaching { $target } sets of { $muscle } takes about { $needed } sessions; you did { $sessions }.
why-taper-intensity = Loads dropped on { $dropped } of { $compared } lifts during the taper.
why-deload-due = { $count ->
    [one] { $count } week into the phase: a lighter week may help.
   *[other] { $count } weeks into the phase: a lighter week may help.
}
why-effort-rising = Sets feel harder at the same weights on { $rising } of { $compared } lifts. A lighter week may help.
pair-horizontal = Push against pull
pair-deltoids = Front against rear delts
pair-vertical = Overhead push against pull-ups
pair-quads-hamstrings = Quads against hamstrings
pair-trunk = Abs against lower back
tag-deficit = Deficit
tag-excess = Excess
tag-imbalance = Imbalance
tag-deload = Deload
tag-exercise = Exercise
tag-frequency = Frequency
tag-intensity = Intensity

## Map and what is missing

map-title = Map
map-front = Front
map-back = Back
map-flip = Turn
map-tap-hint = Pick a muscle to see its detail. Muscles that only help in an exercise count too, but less.
map-ranges = Sets per week · range
map-see-missing = See what's missing
map-deficits = { $count ->
    [one] { $count } deficit
   *[other] { $count } deficits
}
map-empty-title = Nothing logged in this period
map-empty-body = Your first sessions fill the map. Deficits show once a week is over.
map-empty-action = Log a session
period-week = Week
period-month = Month
period-three-months = 3 months
legend-volume = volume
legend-excess = excess
legend-deficit = deficit
missing-title = What's missing
missing-subtitle = { $count ->
    [one] { $count } suggestion for your week · you decide
   *[other] { $count } suggestions for your week · you decide
}
missing-suggested = Suggestions
missing-exercises-for = See exercises for this muscle
missing-empty-title = Nothing to compare yet
missing-empty-body = Myos needs a week of training to tell what's missing. Until then, log what you do.
missing-empty-action = Log a session
missing-empty-note = Set a goal so there are ranges to compare with.
missing-disclaimer = An estimate from your log and reference ranges. It does not replace a health professional.

## Muscle detail

muscle-this-week = sets this week
muscle-status-deficit = Deficit · { $diff }
muscle-status-excess = Excess · { $diff }
muscle-range = Range { $min }–{ $upper }
muscle-range-source = for your goal
muscle-estimated = ≈ { $count } estimated
muscle-estimated-short = ≈ estimated
muscle-sides = Left { $left } · right { $right }
muscle-weeks = Last 8 weeks
muscle-weeks-summary = Sets per week over the last eight weeks
muscle-sources = Where it comes from
muscle-no-sources = Nothing trained it this week.
muscle-see-exercises = See suggested exercises
muscle-empty-title = No data for this muscle
muscle-empty-body = Log a session and it shows here.
sets-count = { $count ->
    [one] { $count } set
   *[other] { $count } sets
}
unit-sets = sets
unit-meters = m
unit-yards = yd
unit-minutes = min

## Logging

register-title = What did you do?
register-subtitle = Everything goes to the same history. Works offline.
register-recent = Recent
register-recent-detail = { $day } · { $count ->
    [one] { $count } exercise
   *[other] { $count } exercises
}
register-repeat = Repeat
register-import = Import from Apple Health or Health Connect
live-title = Session
live-minimize = Minimize the session
live-finish = Finish
live-finish-title = Finish the session?
live-finish-body = { $count ->
    [one] { $count } set logged. You can still add or edit sets later.
   *[other] { $count } sets logged. You can still add or edit sets later.
}
live-offline = Offline · saved on this device
live-exercise-of = Exercise { $current } of { $total }
live-exercise-overline = Exercise { $current } of { $total }
live-how = How
live-weight = Weight
live-ballast = Added weight
live-reps = Reps
live-reps-unit = reps
live-time = Time
live-distance = Distance
live-rir = Reps you had left
live-rpe = Effort (RPE)
live-superset = Alternate with another exercise
live-set-done = Set done
live-save-set = Save set
live-delete-set = Delete set
live-add-exercise = Add exercise
live-previous = Previous
live-next = Next
live-empty-title = Add your first exercise
live-empty-body = Search the library or pick one for a muscle.
live-none-title = No session in progress
live-none-body = It was finished or deleted. Start a new one when you're ready.
sets-col-set = Set
sets-col-previous = Previous
sets-col-reps = Reps
sets-col-result = Result
sets-col-rir = Left
sets-col-rpe = RPE
set-reps-only = { $count ->
    [one] { $count } rep
   *[other] { $count } reps
}
set-empty = Nothing logged
side-left = Left
side-right = Right
stroke-freestyle = Freestyle
stroke-backstroke = Backstroke
stroke-breaststroke = Breaststroke
stroke-butterfly = Butterfly
rest-label = Rest
rest-done = Rest over
rest-skip = Skip rest
rest-alarm-title = Rest over
rest-alarm-body = Time for the next set.
edit-set-title = Edit set

## Summary

summary-overline = Session saved
summary-headline-in-range = { $muscle } is back in range
summary-headline-sets = { $count ->
    [one] { $count } set logged
   *[other] { $count } sets logged
}
summary-duration = duration
summary-sets = sets
summary-volume = volume
summary-done = Done
summary-see-sets = See and edit the sets
summary-new-record = New record
summary-record-delta = { $delta } vs. { $when }
summary-more-records = { $count ->
    [one] One more record
   *[other] { $count } more records
}
summary-feeling = How did it feel?
feeling-light = Light
feeling-good = Good
feeling-hard = Hard
feeling-at-limit = At the limit
session-feeling = Felt: { $feeling }
summary-empty-title = This session has no sets
summary-empty-body = Nothing was logged in it.
record-one-rep-max = Best estimated 1RM
record-heaviest-for-reps = Heaviest for { $count ->
    [one] { $count } rep
   *[other] { $count } reps
}
record-most-reps-at = Most reps at { $load }
record-session-volume = Most volume in a session
record-most-reps = Most reps
record-longest-hold = Longest hold
record-longest-distance = Longest distance
record-longest-duration = Longest session
record-fastest-pace = Fastest pace

## Progress and history

progress-title = Progress
progress-one-rep-max = Estimated 1RM
progress-chart = Estimated one-rep max over time
progress-records = Records
progress-sessions = Sessions
progress-empty-title = No history yet
progress-empty-body = Your strength and records show here once you log.
progress-empty-note = Each lift gets its estimated 1RM from your sets.
history-title = History
session-detail-summary = { $count ->
    [one] { $count } set · choose one to edit it
   *[other] { $count } sets · choose one to edit it
}
session-delete = Delete session
session-delete-title = Delete this session?
session-delete-body = Its sets stop counting toward your week. This can't be undone.
session-gone-title = Session not found
session-gone-body = It was deleted, maybe on another device.

## Library and exercise

library-title = Exercise library
library-add-title = Add exercise
library-search = Search exercises
library-my-equipment = My equipment
library-for-muscle = For your { $muscle }
library-count = { $count ->
    [one] { $count } exercise
   *[other] { $count } exercises
}
library-more = { $count ->
    [one] { $count } more: refine the search to see it
   *[other] { $count } more: refine the search to see them
}
library-add = { $count ->
    [one] Add { $count } exercise
   *[other] Add { $count } exercises
}
library-none-title = No exercise matches
library-none-body = Try other words or fewer filters.
library-clear = Clear filters
library-no-catalog-body = The exercise catalog is still being installed. It's ready in a moment.
exercise-unnamed = Unnamed exercise
exercise-tab-muscles = Muscles
exercise-tab-history = Your history
exercise-primary = Main muscles
exercise-secondary = Also works
exercise-kind = Kind
exercise-equipment = Equipment
exercise-level = Level
exercise-unknown = This device doesn't know this exercise yet. Its muscles show once the catalog syncs.
exercise-variants = Variants for your equipment
exercise-add-to-session = Add to session
exercise-start-with = Start a session with it
exercise-history-empty-title = You haven't done it yet
exercise-history-empty-body = Your records and estimated 1RM show here after your first sets.
exercise-gone-title = Exercise not found
exercise-gone-body = It may have been removed from the catalog.
exercise-tab-how = How it's done
movement-pause = Pause the movement of { $name }
movement-play = Play the movement of { $name }
movement-front = Front
movement-side = Side
movement-back = Back
technique-update-title = Steps come with an update
technique-update-body = The exercise catalog on this device is older than step-by-step instructions. They show here once it updates.
technique-none-title = No instructions for this exercise
technique-none-body = The catalog has no steps for this exercise yet. Its muscles and your history are still here.
technique-in-english = These steps are only in English for now.
technique-source = Source: free-exercise-db
technique-source-translated = Source: free-exercise-db, translated by Myos
technique-guide = How it's done
technique-steps = Steps
technique-last-time = Your last time
technique-swap = Swap
technique-swap-title = Swap for
technique-swap-none = No variants for your equipment.
technique-open-detail = See details

## Me

me-title = Me
me-weight = Weight
me-weigh = Weigh in
me-weight-more = { $count ->
    [one] Log { $count } more weigh-in to see the trend.
   *[other] Log { $count } more weigh-ins to see the trend.
}
me-weight-trend = Trend { $weight }
me-account = Account
me-sign-in = Create an account or sign in
me-sharing = Shared with
me-sharing-empty-title = You don't share data with anyone
me-sharing-empty-body = If a trainer or nutritionist invites you, you'll see the request here and choose what to share.
weigh-in-title = Weigh in
weigh-in-subtitle = Saved encrypted on this device.
weigh-in-failed = The weight couldn't be saved. Try again.
appearance-title = Appearance
appearance-subtitle = Light, dark, or follow the system.

## Sign-in

sign-in-title = Your account
sign-in-subtitle = Sync across devices and share with your professionals.
sign-in-optional = Myos works without an account and offline.
sign-in-email-heading = Or with your email
sign-in-email = Email
sign-in-email-hint = you@example.com
sign-in-send-code = Send me a code
sign-in-code = Code
sign-in-code-hint = The 8 characters we sent you, like K7QM-2XPA
sign-in-verify = Sign in
sign-in-mismatch = This device holds another account's data. Sign this account out to keep it, export a copy, or erase it to continue.
sign-in-erase-continue = Erase and continue
sign-in-keep-data = Sign out and keep the data
sign-in-export-first = Export a copy first
sign-in-erase-title = Erase the other account's data?
sign-in-erase-body = Everything on this device from the other account is deleted. What it never synced can't be recovered.
sign-in-code-sent-to = We sent a code to { $email }.
sign-in-resend = Send the code again
sign-in-other-email = Use another email
sign-in-code-locked = Too many tries for this code. Send a new one.
reauth-title = Confirm it's you
reauth-body = Sign in again with Google or Apple, or with a code sent to one of your addresses. Then the change goes ahead.
reauth-email = One of your addresses
reauth-confirm = Confirm

## Links

link-routine-title = Shared routine
link-invitation-title = Invitation
link-org-title = Join an organization
link-offline-title = You're offline
link-offline-body = Opening a link needs a connection. Try again when you're back online.
link-sign-in-title = Sign in to continue
link-sign-in-body = This link needs your account.
link-routine-copy = Copy
link-routine-follow = Follow
link-routine-detail = { $days ->
    [one] { $days } day
   *[other] { $days } days
} · { $exercises ->
    [one] { $exercises } exercise
   *[other] { $exercises } exercises
}
link-routine-loads = Includes the loads.
link-routine-no-loads = Loads are yours to set.
link-routine-save = Save a copy
link-routine-follow-action = Follow the routine
link-routine-saved = Routine saved
link-routine-saved-body = It's in your routines now.
link-invitation-from = { $name }, { $kind }
link-invitation-from-org = { $name }, { $kind } at { $org }
link-invitation-body = Wants to follow your training. You choose what to share and can stop at any time.
link-invitation-share = What you share
link-invitation-cycle = Cycle data is shared only if you turn it on above.
link-invitation-cycle-limited = Only today's status (period or not)
link-invitation-cycle-full = Every cycle record
link-invitation-accept = Share and accept
link-invitation-revocable = You can revoke access whenever you want.
link-invitation-accepted = Invitation accepted
link-invitation-accepted-body = They now see what you chose to share.
link-org-body = You were invited to join a gym or team as a member of staff.
link-org-join = Join
link-org-joined = You joined
link-org-joined-body = The organization shows in your professional panel.
grant-training = Training
grant-body = Body
grant-diet = Diet
grant-wellbeing = Wellbeing
grant-cycle = Cycle
pro-trainer = trainer
pro-nutritionist = nutritionist
pro-other = professional

## Onboarding

welcome-title = See which muscles you're working.
welcome-body = Log strength, cardio, calisthenics and swimming. Myos shows the impact on each muscle and what's missing.
welcome-start = Get started
welcome-have-account = I already have an account
welcome-offline = Works without an account and offline.
welcome-not-medical = Myos gives estimates, not medical advice.
onboarding-step-of = Step { $current } of { $total }
onboarding-keys-hint = Enter to continue · Esc to go back
onboarding-goal-title = What are you after?
onboarding-goal-subtitle = It sets your volume ranges. You can change it anytime.
onboarding-training-title = What do you train?
onboarding-training-subtitle = Pick everything you do.
onboarding-days = Days per week
onboarding-level = Level
onboarding-start-title = Where are you starting from?
onboarding-start-subtitle = So we know whether to measure first or go straight to your plan.
start-continuous = Training steadily
start-continuous-detail = Three months or more without stopping
start-returning = Months without training
start-returning-detail = Starting again
start-beginner = Never trained
start-beginner-detail = Starting from zero
start-injury = Back from an injury
start-injury-detail = I want to go carefully
start-calibration-title = We start with two calibration weeks
start-calibration-body = Guided tests find how much you lift and last. Meanwhile no deficits are marked.
start-calibration-injury = Guided tests find how much you lift and last. Meanwhile no deficits are marked. With an injury, check with a professional first.
onboarding-equipment-title = What do you train with?
onboarding-equipment-subtitle = We only suggest exercises you can do.
onboarding-equipment-gym = Full gym
onboarding-equipment-barbell = Barbell and plates
onboarding-equipment-machines = Machines
onboarding-equipment-note = Train in several places? Later you can add equipment profiles (home, gym, travel) and pick one when you start.
onboarding-equipment-profile = My equipment
onboarding-body-title = Your body
onboarding-body-subtitle = Optional. It fine-tunes your ranges and calorie estimates.
onboarding-body-weight = Weight ({ $unit })
onboarding-body-weight-hint = 78.4
onboarding-body-height = Height (cm)
onboarding-body-height-hint = 178
onboarding-body-year = Year of birth
onboarding-body-year-hint = 1994
onboarding-body-year-error = Check the year: Myos is for people 16 and over.
onboarding-body-sex = Sex for range estimates
sex-female = Female
sex-male = Male
sex-other = Prefer not to say
onboarding-body-private = Saved encrypted on this device. Shared only if you allow it.
onboarding-connect-title = Bring what you already measured
onboarding-connect-subtitle = Import workouts from your watch or apps so the map doesn't start empty.
connect-health = Health
connect-health-detail = Workouts, weight and sleep already on your phone
connect-health-connecting = Connecting and importing your data…
connect-health-connected = Connected. Your data is in Myos.
connect-health-refused = You didn't allow access, so nothing was imported.
connect-health-refused-help = If the permission no longer shows up when you retry, turn it on in Health Connect: App permissions, Myos.
connect-health-failed = We couldn't connect. Your data stays as it was.
connect-health-start = Connect
connect-health-open = Open Health Connect
connect-install = Install
connect-update = Update
connect-notifications = Reminders
connect-notifications-detail = Every morning at { $time }, how you woke up
connect-notifications-on = On. Change them in Settings.
connect-notifications-more = We also ask how it felt when you finish a workout and don't say. Change the times in Settings, Notifications.
connect-allow = Allow
connect-done = Done
connect-privacy = We only ask to read workouts, distance and heart rate, and to write the weight you log. We never post anything.
onboarding-see-map = See my map

## Starter routine (E1)
starter-overline = TO START
starter-title = { $split } · { $level }
starter-body = Built from your goal and your equipment.
starter-minutes = ≈ { $minutes } min
starter-exercises = { $count ->
    [one] { $count } exercise
   *[other] { $count } exercises
}
starter-equipment-more = { $first } +{ $count }
starter-split-full-body = Full body
starter-split-upper-lower = Upper and lower
starter-split-five = Five-day split
starter-focus-full-body = Full body
starter-focus-upper = Upper body
starter-focus-lower = Lower body
starter-focus-push = Push
starter-focus-pull = Pull
starter-focus-legs = Legs
starter-routine-name = Starter · { $split }
starter-day = Day { $number } · { $name }
starter-sets-reps = { $sets } × { $min }–{ $max }
starter-sets-reps-fixed = { $sets } × { $reps }
starter-rest = Rest { $rest }
starter-sheet-title = Starter routine
starter-sheet-subtitle = { $title } · ≈ { $minutes } min a session
starter-sheet-created = { $name } · ≈ { $minutes } min a session · in your routines
starter-missing = Nothing fits your equipment for: { $slots }. Add equipment to fill them in.
starter-assumed-days = You didn't say how many days you train, so it's built for 3.
starter-estimate = Sets, reps, rest and length are an estimated starting point. Adjust them to how you feel.
starter-create = Create routine
starter-create-failed = The routine couldn't be saved. Try again.
starter-start = Start day 1
starter-created-overline = YOUR ROUTINE
starter-created-body = { $days ->
    [one] { $days } day a week, saved in your routines.
   *[other] { $days } days a week, saved in your routines.
}
starter-nothing-fits = No exercise in the catalog fits your equipment for a starter routine. You can still log what you do.
starter-gone = There's no starter routine to show.
starter-slot-squat = squat
starter-slot-hinge = hinge
starter-slot-horizontal-push = press
starter-slot-horizontal-pull = row
starter-slot-vertical-push = overhead press
starter-slot-vertical-pull = pull-down
starter-slot-lunge = lunge
starter-slot-hip-thrust = hip thrust
starter-slot-leg-curl = leg curl
starter-slot-calves = calves
starter-slot-lateral-raise = lateral raise
starter-slot-rear-delts = rear delts
starter-slot-biceps = biceps
starter-slot-triceps = triceps
starter-slot-core = core
exercise-role-share = { $role } · { $share }
exercise-role-primary = main
exercise-role-secondary = assists
exercise-role-stabilizer = stabilizes
exercise-needs = { $kind } · { $equipment }
progress-subtitle = Strength, body and records
progress-exercises = Exercises
progress-row-1rm = 1RM { $value }
progress-desk-title = { $exercise } · estimated 1RM
progress-window-8w = 8 wk
progress-window-6m = 6 months
progress-window-all = All
progress-change = { $change } · { $window }
progress-window-few = Not enough estimates in this period for a trend.
welcome-desk-title = Your training, muscle by muscle
first-steps-title = Make the most of it
first-steps-body = Complete your body
first-steps-body-detail = Age, height and a weigh-in
first-steps-routine = Choose or create a routine
first-steps-routine-detail = Or ask your trainer for one
first-steps-health = Connect your health app
first-steps-health-detail = So you don't log things twice
first-steps-diet = Set up your nutrition
first-steps-diet-detail = Quick or detailed
first-steps-count = { $done } of { $total } · do them whenever you like
legend-title = Legend
legend-level-0 = no work
legend-level-1 = low
legend-level-2 = medium
legend-level-3 = in range
map-desk-title = Volume per muscle
map-alerts = { $count ->
    [one] 1 alert
   *[other] { $count } alerts
}
map-nothing-missing = Nothing is missing this week.
map-no-sessions = No sessions in the last two months.
map-log-session = Log session
map-hover-hint = Point at a muscle to see its sets and range; click it for the detail
map-hover-sets-range = { $sets } sets · range { $min }–{ $upper }
map-hover-sets = { $sets } sets · no range yet
map-groups-title = Sets per week
map-group-push = Push
map-group-pull = Pull
map-group-legs = Legs
map-week-label = W{ $n }
map-groups-note = The last { $n } weeks, W{ $n } is this one. Push: chest, front and side deltoids, triceps. Pull: back, rear deltoids, trapezius, biceps, forearms. Legs: thighs, glutes, hips, calves.
map-groups-summary = This week: push { $push }, pull { $pull }, legs { $legs } sets
map-groups-empty = Nothing logged in the last eight weeks.
link-invitation-name = How { $name } will see you
link-invitation-name-help = Your name or a nickname; you can leave it empty.
live-keep-going = Keep training
live-finish-left = { $left } of { $total } exercises are left: { $names }.
live-finish-more = { $names } and { $count } more
live-target-range = Do { $sets } { $sets ->
    [one] set
   *[other] sets
} of { $min } to { $max } reps.
live-target-fixed = Do { $sets } { $sets ->
    [one] set
   *[other] sets
} of { $reps } reps.
live-target-sets = Do { $sets } { $sets ->
    [one] set
   *[other] sets
}.
live-target-lighter = Fewer today (usually { $sets }).
live-target-effort = { $count ->
    [one] Stop when you feel you could do 1 more.
   *[other] Stop when you feel you could do { $count } more.
}
live-target-limit = Go as far as you can with good form.
live-target-rest = Rest { $rest } between sets.
live-more-options = More options
live-one-side = One side at a time
live-one-side-detail = For one-arm or one-leg exercises: log the left, then the right.
live-superset-detail = Superset: one set of this, one of the other right after, and only then you rest.
live-another-set = Another set
rest-less = 15 seconds less
rest-more = 15 seconds more
load-hint-bar = Log the total: the bar plus every plate.
load-hint-hand = Log what one dumbbell weighs, even if you use two.
load-hint-machine = Log the number on the machine. If it takes plates, add up the plates.
load-hint-body = Leave it at 0 if you only use your body.
load-hint-other = Log the weight you move on each rep.
load-plates-open = Work it out from the plates
load-plates-close = Hide the maths
load-plates-bar = How heavy is the bar?
load-plates-side = Plates on each side
load-plates-total = { $bar } + { $side } + { $side } = { $total }
effort-question = How many more could you have done?
effort-question-rpe = How hard was it?
effort-how = Think how many more reps you could do with good form. It is optional and helps pick your next weight.
effort-none-left = Not one more: that was your limit.
effort-some-left = { $count ->
    [one] You had 1 more: very hard.
   *[other] You had { $count } more: good effort.
}
effort-many-left = You had 4 or more: you can go heavier next time.
summary-headline-partial = You did { $done } of { $total } exercises
summary-helped = Also helped, without being the focus: { $muscles }.
summary-item-partial = { $done } of { $planned } sets
summary-item-left = Not done today
summary-routine-sets = { $done } of { $planned } sets
summary-routine-left = Only what you did counts. What was left adds nothing to your map or your week.
starter-update-overline = NEW VERSION OF YOUR ROUTINE
starter-update-title = Shorter and easier to start
starter-update-title-more = Your routine, one step up
starter-update-body = Fitted to how you have been training. Your saved sessions do not change.
starter-update-action = Use this version
starter-update-done = Routine updated
starter-first-weeks = The first weeks are short on purpose: two sets per exercise and machines that are easy to learn. After about six sessions we suggest adding a little.
day-load-title = Shorter session today
day-load-offer-title = Want a shorter session today?
day-load-check-in = From what you told us in today's check-in, the sets go down to { $share }.
day-load-cycle = From what you logged, the sets go down to { $share }.
day-load-offer-body = If your body asks for less today, we do { $share } of the sets. If you feel fine, train as usual.
day-load-whole = Do the whole one
day-load-lighter = Do the short one
