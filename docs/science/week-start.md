# The week's first day and weekly volume

Myos lets the user choose the day their weeks start on
(`Preferences::week_start`, synced; unset = the region's first day of the
week from CLDR through istmo-i18n). This page says why that choice changes
how history is grouped but not what the analysis concludes about it.

## What a "week" is in the evidence

The ranges Myos compares volume with (`volume-ranges.md`, range model v2)
come from studies that prescribe and count **sets per muscle per week**:
the dose is the number of sets in a seven-day training cycle [32] [22].
None of them ties the cycle to a calendar day: participants start on the
day the study starts and repeat the same seven-day cycle, so "Monday to
Sunday" is a convention of reporting, not part of the dose.

With weekly volume held equal, how the sets are spread over the days of the
cycle (frequency) changes hypertrophy little [31] [22]. Moving the first day
of the week moves where the cycle is cut, which at most moves a session
from one week to the next; the volume per seven days the user trains with
is the same.

## What follows for the app [derived]

- **Ranges are unchanged.** A range is per seven days; it applies to any
  seven consecutive days. No model number depends on the start day, so the
  range model version does not change with it.
- **Totals over several weeks are unchanged.** The map over four or twelve
  weeks averages whole weeks; shifting the cut by up to six days changes
  which days fall at the window's edges, not the mean dose per week of a
  steady routine.
- **A single week may read differently.** A session on the cut day belongs
  to one week or the other, so the "this week" figure and its deficit can
  differ for the week the setting changes, exactly as two people with the
  same sessions and different week starts see different weeks. This is
  grouping, not a change of the science.
- **Recompute.** Cached weekly volume (`derived.db` `week_volume`,
  `week_summary`) is keyed by each week's first day, so the start day is
  part of the cache key (`derived_meta` `week_start`): changing it rebuilds
  every week from the logged sets, nothing logged changes. Suggestions
  already made keep the week they were made for (`suggestion.week_day`);
  their dedupe compares days (`OPEN_DAYS` = 14), so a week shifted by up to
  six days never raises the same finding twice.
- **Professionals.** A client's summary carries the first day of the
  client's week (`PublishSummary::week_first_day`); every weekly figure in
  it is one of the client's own weeks, and the panel labels them so.
  Averages over clients (DP5) are averages of whole weeks, whatever day each
  client's week starts on.

## References

Numbers in brackets are those of `volume-ranges.md`:

- [22] Pelland JC, Remmert JF, Robinson ZP, Hinson SR, Zourdos MC. The
  Resistance Training Dose Response: Meta-Regressions Exploring the Effects
  of Weekly Volume and Frequency on Muscle Hypertrophy and Strength Gains.
  *Sports Med.* 2026;56(2):481–505. https://doi.org/10.1007/s40279-025-02344-w
- [31] Schoenfeld BJ, Grgic J, Krieger J. How many times per week should a
  muscle be trained to maximize muscle hypertrophy? A systematic review and
  meta-analysis of studies examining the effects of resistance training
  frequency. *J Sports Sci.* 2019;37(11):1286–1295.
  https://doi.org/10.1080/02640414.2018.1555906
- [32] Schoenfeld BJ, Ogborn D, Krieger JW. Dose-response relationship
  between weekly resistance training volume and increases in muscle mass: A
  systematic review and meta-analysis. *J Sports Sci.* 2017;35(11):1073–1082.
  https://doi.org/10.1080/02640414.2016.1210197
