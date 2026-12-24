## Diet (N1–N5, DB4, M8 diet card, E5)

nav-diet = Nutrition
diet-title = Nutrition
diet-today = Today
diet-pick-day = Pick a day
diet-previous-day = Previous day
diet-next-day = Next day
diet-energy = Energy
diet-protein = Protein
diet-carbs = Carbs
diet-fat = Fat
diet-of-target = of { $target }
diet-of-grams = { $value } / { $target }
diet-estimate = ≈ { $value }
diet-meal = Meal
diet-slot-breakfast = Breakfast
diet-slot-lunch = Lunch
diet-slot-dinner = Dinner
diet-slot-snack = Snack
diet-slot-pre = Pre-workout
diet-slot-post = Post-workout
diet-size-small = Light
diet-size-medium = Normal
diet-size-large = Large
diet-protein-low = Little
diet-protein-medium = Some
diet-protein-high = Plenty
diet-day-training = Training day
diet-day-rest = Rest day
diet-day-any = Every day
diet-plan-own = Your plan
diet-plan-professional = { $name }'s plan · nutritionist
diet-plan-professional-unnamed = Your nutritionist's plan
diet-meal-numbers = { $energy } · { $protein } prot.
diet-quick-unknown = Quick log · no estimate yet
diet-energy-unknown = Energy unknown
diet-quick-detail = { $size } plate, { $protein } protein
diet-from-plan = { $foods } · from the plan
diet-swapped = { $foods } · allowed swap
diet-changed = { $foods } · you changed the plan
diet-ate-it = I ate it
diet-log-another = Log another meal
diet-log-meal = Log meal
diet-approximate = Calories are approximate · adjust portions in each meal.
diet-hidden = { $count ->
    [one] { $count } meal was logged by a newer version of Myos and isn't shown.
   *[other] { $count } meals were logged by a newer version of Myos and aren't shown.
}
diet-no-plan-banner = No nutrition plan: meals are counted without targets.
diet-no-plan-action = See plan
diet-no-plan-title = No nutrition plan
diet-no-plan-body = Write your own targets and meals, or receive the plan your nutritionist sends.
diet-empty-title = No meals logged
diet-empty-body = Choose how you want to log. You can change it any time.
diet-mode-quick = Quick
diet-mode-quick-detail = Approx. kcal and protein · 10 s
diet-mode-detailed = Detailed
diet-mode-photo = Photo · soon
diet-mode-detailed-detail = Foods, portions and macros
diet-projection-row = Where your weight is heading
diet-done = Done
diet-when = { $slot } · { $time }
diet-when-title = When did you eat?
diet-which-meal = Which meal
diet-log-slot = Log { $meal }
diet-save-slot = Save { $meal }
diet-meal-gone-title = No meal open
diet-meal-gone-body = Go back and start a new one from the day.
diet-delete = Delete meal
diet-delete-title = Delete this meal?
diet-delete-body = It leaves the day and the totals. This can't be undone.

## Quick log (N3)

diet-quick-title = How much did you eat?
diet-quick-protein = Protein
diet-quick-tip = Tip: "Plenty" ≈ a palm of meat, fish or eggs (30 g).
diet-quick-basis-history = { $meals ->
    [one] from { $meals } of your past meals at this time
   *[other] from { $meals } of your past meals at this time
}
diet-quick-basis-plan = from the meal your plan has at this time
diet-quick-basis-none = No estimate yet: log 3 meals in detail at this time and it will show here.
diet-quick-needs-protein = Choose how much protein it had.
diet-frequent = Frequent
diet-frequent-line = { $name } · { $energy }

## Detailed log (N2)

diet-search = Search foods
diet-search-hint = Search the catalog, scan a barcode or pick a food you ate recently.
diet-search-none-title = Nothing found
diet-search-none-body = Check the spelling, or create the food with its label.
diet-in-meal = In this meal
diet-recent = Recent
diet-food-detail = { $amount } · { $energy }
diet-food-brand = { $detail } · { $brand }
diet-food-saved = { $detail } · saved meal
diet-portions = { $count } u.
diet-unit-grams = Grams
diet-amount = Amount
diet-amount-portion = { $portion } · { $grams }
diet-amount-save = Save changes
diet-remove-food = Remove food
diet-needs-food = Add at least one food.
diet-this-meal = This meal
diet-meal-total-line = { $energy } · { $protein } protein
diet-plan-kcal = Plan: { $energy }
diet-save-frequent = Save as a frequent meal
diet-saved-frequent = Saved: it shows under Frequent.
diet-off-attribution = Product data: Open Food Facts ({ $license }), open data from people around the world.

## Barcode

diet-scan = Scan barcode
diet-scan-prompt = Point at the product's barcode
diet-barcode-type = Type a barcode
diet-barcode-title = Scan a product
diet-barcode-type-title = Type a barcode
diet-barcode-subtitle = Products of your region come from Open Food Facts; your own foods come first.
diet-barcode-field = Barcode
diet-barcode-hint = 8 to 14 digits under the bars
diet-barcode-invalid = A barcode has 8 to 14 digits.
diet-barcode-look-up = Look up
diet-barcode-found = Found
diet-barcode-own = One of your foods
diet-barcode-add = Add to the meal
diet-barcode-choose = Choose the amount
diet-per-100 = { $energy } per 100 g
diet-barcode-not-found = We don't know this product
diet-barcode-not-found-body = It isn't in the products of your region. Create it with the label and it will be found next time.
diet-barcode-no-products = No products for your region yet
diet-barcode-no-products-body = There's no Open Food Facts download for your region yet. Create the food with its label; your foods are always found.
diet-scan-denied = Myos can't use the camera. Allow it in the system settings, or type the number.
diet-scan-unavailable = This device has no barcode scanner. Type the number instead.
diet-scan-unavailable-device = No camera scanner on this device: type the number under the bars.
diet-scan-failed = The scanner didn't work. Try again or type the number.

## Create a food

diet-create-food = Create food
diet-create-food-subtitle = Copy the label: values per 100 g.
diet-create-food-save = Save food
diet-food-name = Name
diet-food-name-missing = Give the food a name.
diet-food-name-hint = e.g. Cereal bar
diet-food-energy-hint = as on the label, e.g. 410
diet-food-brand-field = Brand (optional)
diet-food-energy-field = Energy per 100 g ({ $unit })
diet-food-energy-missing = Enter the energy per 100 g.
diet-food-per-100 = { $nutrient } per 100 g (g, optional)
diet-food-portion-field = Household portion (optional, e.g. 1 bar)
diet-food-portion-grams = Grams in that portion

## Nutrition plan (N4)

diet-plan-title = Nutrition plan
diet-plan-edit = Edit plan
diet-plan-create = Create my plan
diet-plan-today = Today · { $kind }
diet-plan-meal-time = { $name } · { $time }
diet-plan-meal-empty = No foods
diet-plan-food = { $name } { $amount }
diet-plan-no-meals = No meals in this day type.
diet-thousands = { $value }k
diet-free = free
diet-no-targets = No targets
diet-target-protein = { $amount } protein
diet-target-carbs = { $amount } carbs
diet-target-fat = { $amount } fat
diet-plan-swaps-professional = You can swap a meal for an equivalent one. { $name } sees the change; there's no need to ask.
diet-plan-swaps-professional-unnamed = You can swap a meal for an equivalent one. Your nutritionist sees the change; there's no need to ask.
diet-plan-swap-group = { $name }: { $foods }
diet-plan-guidance-title = Guidance for { $goal }
diet-plan-guidance-protein = For your last weigh-in: { $min } to { $high } g of protein a day.
diet-plan-from-professional-note = Only your nutritionist changes this plan. Your meals are compared with it.
diet-plan-empty-body = A plan sets targets for training and rest days and the meals you aim for. Days are compared with it.
diet-plan-empty-note = When your nutritionist sends you a plan, it shows here.
diet-plan-own-name = My plan
diet-plan-name = Plan name
diet-plan-name-missing = Give the plan a name.
diet-plan-every-day = Same every day
diet-plan-split = Training and rest
diet-plan-targets = Daily targets
diet-plan-target-energy = Energy (kcal)
diet-plan-target-protein = Protein (g)
diet-plan-target-carbs = Carbs (g)
diet-plan-target-fat = Fat (g)
diet-plan-target-invalid = A whole number, or leave it empty.
diet-plan-meals = Meals
diet-plan-add-meal = Add meal
diet-plan-add-food = Add food
diet-plan-search-hint = Type the name of a food.
diet-plan-search-none = Check the spelling.
diet-plan-remove-meal = Remove meal
diet-plan-time = Time
diet-plan-no-time = No time
diet-plan-delete = Delete plan
diet-plan-delete-title = Delete your plan?
diet-plan-delete-body = Days you logged stay; they're no longer compared with this plan.

## Desktop (DB4)

diet-desk-no-plan = No nutrition plan
diet-desk-week = Plan of the week
diet-desk-week-empty = Without a plan there are no targets per day.
diet-desk-projection-empty = Weigh in a few times over two weeks to see where your weight is heading.
estimate-tag = ≈ estimate

## Projection (N5)

projection-title = Projection
projection-if = If you keep this up
projection-band = { $low } – { $high } { $unit }
projection-by = by { $day }
projection-today = today
projection-basis = Based on { $balance } a day on average (last 6 weeks). The band widens because the future is less certain.
projection-goal = Goal
projection-goal-none = No weight goal
projection-goal-target = { $weight } { $unit }
projection-goal-by = { $target } by { $day }
projection-goal-set = Set a weight goal
projection-goal-change = Change goal
projection-goal-reached = You're at your goal.
projection-goal-stalled = There's no clear trend toward your goal yet.
projection-goal-wrong-direction = Your weight is moving away from your goal.
projection-goal-out-of-reach = At this pace your weight levels off before the goal.
projection-goal-eta = You'd get there around { $day } (between { $earliest } and { $latest }).
projection-goal-eta-open = You'd get there around { $day } (from { $earliest }).
projection-goal-late = { $when } That's after the day you chose.
projection-seen = What we see in your data
projection-intake = You eat ≈ { $intake } a day ({ $days ->
    [one] { $days } fully logged day
   *[other] { $days } fully logged days
})
projection-expenditure = So you'd spend ≈ { $expenditure } a day. An estimate: a missed snack in the log moves it.
projection-intake-none = Not enough detailed days
projection-intake-none-body = Log every meal of 7 days in detail to see what you eat and spend.
projection-pace = You change { $rate } { $unit } a week
projection-pace-fast = Faster than the { $limit } { $unit } a week { $goal } recommends: losing too fast costs muscle.
projection-pace-ok = Within the pace { $goal } recommends.
projection-confidence = Confidence: { $level }
projection-confidence-low = low
projection-confidence-moderate = moderate
projection-confidence-high = high
projection-confidence-body = { $points ->
    [one] { $points } day with a weigh-in
   *[other] { $points } days with weigh-ins
} over { $days ->
    [one] { $days } day.
   *[other] { $days } days.
}
projection-not-enough = Not enough weigh-ins yet
projection-not-enough-body = { $count ->
    [one] Weigh in { $count } more time
   *[other] Weigh in { $count } more times
} { $days ->
    [0] to see where your weight is heading.
    [one] over at least { $days } more day to see where your weight is heading.
   *[other] over at least { $days } more days to see where your weight is heading.
}
projection-stale = Your last weigh-in is old
projection-stale-body = The last one was on { $day }. Weigh in again to project from today.
projection-no-data = No weigh-ins yet
projection-no-data-body = Weigh in a few times a week to see your trend and where it leads.
projection-disclaimer = Projections and suggestions are estimates. They don't replace your nutritionist.
projection-goal-title = Weight goal
projection-goal-subtitle = The projection says when you'd get there.
projection-goal-date = By a date
projection-goal-no-date = No date
projection-goal-remove = Remove goal

## Yo (M8, E5) and logging body measurements

me-body-fat = Body fat %
me-waist = Waist
me-goal = Goal
me-weight-change = { $change } in { $days } days
me-weight-trend-chart = Weight trend
me-diet-today = Today's diet
me-diet-of = / { $target }
me-diet-empty-body = Choose how you want to log. You can change it any time.
measure-hips = Hips
measure-chest = Chest
measure-neck = Neck
measure-arm = Arm
measure-forearm = Forearm
measure-thigh = Thigh
measure-calf = Calf
measure-skinfold = Skinfold
weigh-in-measurements = Measurements (optional)
register-food = Food
register-body = Weight and measurements
unit-grams = { $grams } g
routine-link-scan = Scan QR code
routine-link-scan-prompt = Point at the routine's QR code
routine-link-subtitle-scan = Scan the QR code or paste the link someone sent you.
routine-link-scan-denied = Myos can't use the camera. Allow it in the system settings, or paste the link.
routine-link-scan-unavailable = This device has no QR scanner. Paste the link instead.
routine-link-scan-failed = That code isn't a Myos link, or the scanner failed. Try again or paste the link.
diet-discard-title = Discard this meal?
diet-discard-body = The foods and amounts you added are not saved yet. Discard them or keep logging.
diet-discard = Discard
diet-keep-logging = Keep logging
diet-plan-week = Week
diet-plan-by-weekday = By weekday
diet-plan-by-weekday-split = Each weekday a training day, a rest day or free; off, the day follows whether you trained.
diet-plan-by-weekday-every-day = Each weekday follows the plan or is free.
diet-free-day = Free day
diet-plan-weekday = { $weekday } · { $kind }
diet-plan-today-weekday = Today, { $weekday } · { $kind }
diet-plan-free-body = The plan asks for nothing this day.
diet-plan-day-planned = Planned
