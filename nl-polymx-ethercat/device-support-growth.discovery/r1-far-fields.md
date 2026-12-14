# Device support growth: options from far fields (J)

Input: `brief-problem.md` (problem and requirements D1 to D13) only. No project code or notes read.
Lens: fields far from software that keep a shared part stable while unforeseen members keep being added.
Options are not ranked or judged. Requirement numbers say which requirement an option touches, not how well.

## Reformulations

What the far fields call this problem:

| Field | Their name for it |
|---|---|
| Evolutionary biology | Evolvability; "facilitated variation": conserved core processes that deconstrain what attaches to them |
| Molecular biology | The adaptor problem: one fixed machine, an open set of things it must handle |
| Property law | Numerus clausus (closed list of forms) against freedom of contract (open forms) |
| Product regulation | Essential requirements against technical specifications; conformity assessment |
| Library science | Hospitality of a classification: taking a new subject without revising the schedule |
| Medical coding | Unlisted, temporary and established codes: the path of a new procedure into a closed code set |
| Physiology | Reflexes and subsidiary pacemakers: what the periphery does without the centre |
| Theatre, liturgy | The call and the cue sheet; the Ordinary and the Proper |
| Architecture | Support and infill; shearing layers |
| Treaty law | Articles against technical annexes; tacit acceptance |

Other formulations:

- **Wider.** How does a long-lived institution admit members nobody foresaw without re-ratifying its constitution each time?
- **Narrower.** What is the least a period must do for a device it knows nothing about, and what must a device show before it is let into the period?
- **Inverted, 1.** What if no device code ran in the shared period at all (each device keeps its own rhythm)? See J5.
- **Inverted, 2.** What if supporting a device needed no code (the device describes itself; support is a selection over that description)? See J8.
- **Inverted, 3.** What if changing the shared part were routine and safe instead of rare (a light amendment procedure for part of it)? See J13.

## Worked-out options

J1. Adaptor pair: the period reads only a fixed code

- **In its field.** The ribosome joins whatever amino acid arrives on a tRNA whose anticodon matches the codon; it reads only that match. Which amino acid sits on which tRNA is settled earlier, off the ribosome, by a synthetase enzyme (Crick's adaptor hypothesis, 1955, confirmed by Hoagland and Zamecnik). New amino acids are added to living cells by adding one "orthogonal" tRNA/synthetase pair that claims an unused codon and reacts with nothing already present; the ribosome is not altered.
- **Sources.** https://en.wikipedia.org/wiki/Adaptor_hypothesis ; https://profiles.nlm.nih.gov/spotlight/sc/feature/defining ; https://pmc.ncbi.nlm.nih.gov/articles/PMC10521639 (orthogonal pairs). The detail that the ribosome does not check the amino acid (Chapeville 1962) is from background knowledge; the search named the experiment but did not state the result.
- **Carried over.** The period code handles one fixed shape: a list of adaptors, each owning a byte range of the exchanged image and one step entry, with the device identity as an opaque key. A device model ships in its own package as a pair: a loader that runs at startup, off the period (reads config, does SDO configuration, reads a layout from the device, yields several adaptors for a multi-axis drive or one per IO-Link port), and the adaptor it yields. Each pair carries an orthogonality test: it claims only its own identity key and its own bytes.
- **Touches.** D1, D8, D12, D13.
- **Cost.** The core can give no device-specific check or diagnostic: a wrongly loaded adaptor is carried through faithfully and only the pair's own tests catch it. Behaviour across two devices needs a home that is neither the core nor one pair (a machine-owned adaptor). The one adaptor shape has to suffice for every later device; if it does not, the core changes.

J2. Numerus clausus: closed kinds only where third parties rely on them

- **In its field.** Property law recognises a closed list of right types, because a property right binds third parties who never negotiated it and they must be able to learn cheaply what binds them. Contract law lets two parties agree any form, because it binds only them. A right joins the list when it must hold against outsiders.
- **Sources.** https://en.wikipedia.org/wiki/Numerus_clausus_(law) ; Hansmann and Kraakman, https://law.yale.edu/sites/default/files/documents/pdf/Faculty/Hansmann_Contract.pdf
- **Carried over.** The client port carries only the closed kinds: what any client may rely on without knowing the device. A capability no kind covers stays off the port as a "contract": the machine's own code calls the device's package directly, in process and typed, and offers what it needs as a machine-level operation from the machine's repo. A capability moves onto the list of kinds only when a party other than the machine's own code needs it.
- **Touches.** D7 and its known gap, D2, D3.
- **Cost.** A capability under contract is out of reach of a generic client. The same capability on two machines is written twice until promoted. Promotion is a change to kinds, protocol and client. Machine code must run in the server process with the device packages linked in.

J3. Essential requirements and presumed conformity: admission by declaration, not approval

- **In its field.** EU product law since the "New Approach" puts only short essential requirements in the law. Technical detail lives in voluntary harmonised standards; a product built to one is presumed to conform. The maker assesses, and signs a declaration; no central body approves each product. Without a standard the burden of proof is on the maker. Railways do the same with a physical envelope: a vehicle that fits the loading gauge may run, and the line is not altered for a vehicle. Yacht "box rule" classes: a boat that fits the box races, on a measurement certificate.
- **Sources.** https://boss.cen.eu/reference-material/Guidancedoc/Pages/NewApproach ; https://www.nist.gov/system/files/documents/2017/05/04/eu_commission_blue_guide_2016.pdf ; https://en.wikipedia.org/wiki/Loading_gauge ; https://www.sailingworld.com/racing/box-handicap-or-measurement/
- **Carried over.** The generic part states a handful of essential requirements for anything entering the period (bounded step time, no allocation, no blocking call, defined behaviour when the exchange fails, writes only its own bytes) and ships a conformance kit that runs the real driver under simulation and measures them. A device package calls the kit from its own tests; passing emits a machine-readable declaration, and a machine's build lists the declarations of the devices it links. The gauge (step budget) is one number in one place.
- **Touches.** D6 (by test), D5, D1, D12.
- **Cost.** The kit is shared code to keep, though outside the period. It detects in tests and prevents nothing at run time. Each requirement must be measurable under simulation. A gauge set too tight shuts out a later device, and widening it concerns every machine.

J4. Provisional kinds with a sunset

- **In its field.** US procedure coding has three tiers. Category I: established codes. "Unlisted procedure" codes: a catch-all per area. Category III: temporary codes for emerging procedures, which exist to collect usage data, must be used in preference to an unlisted code, and are archived five years after publication unless converted to Category I. Sign languages follow the same path: a concept with no sign is fingerspelled, and a frequent fingerspelling contracts into a lexicalised sign.
- **Sources.** https://www.ama-assn.org/practice-management/cpt/cpt-code-categories-support-various-stages-innovation ; https://www.lifeprint.com/asl101/fingerspelling/fingerspellinglexicalized.htm
- **Carried over.** Three tiers at the port. Closed kinds, as decided. One "unlisted" kind: named values per device, typed by value type only, checked at run time. Provisional kinds: declared in the device's or machine's own package, with typed client bindings generated from the declaration and an expiry on the declaration; at expiry a provisional kind is promoted into the closed kinds or falls back to unlisted. Use of unlisted and provisional kinds is counted, so promotion is decided on use.
- **Touches.** D7 known gap, D1, D12.
- **Cost.** Whatever uses the unlisted kind has the run-time failures D7 was decided against. The port needs a way to carry bindings generated per package. Someone has to act at each sunset. Promotion is a change to the shared kinds.

J5. Reflex arc and subsidiary pacemakers: protection and rhythm in the periphery

- **In its field.** A withdrawal reflex closes in the spinal cord; the brain receives the signal while the reflex is already under way, and can modulate it but is not in the loop. In the heart every level of the conduction system can pace alone at a slower intrinsic rate; the fastest (sinus node) keeps the others quiet by overdrive suppression, and when its impulses stop arriving the next level "escapes" and paces without being told.
- **Sources.** https://openbooks.lib.msu.edu/introneuroscience1/chapter/spinal-reflexes ; https://en.wikipedia.org/wiki/Reflex_arc ; https://litfl.com/ventricular-escape-rhythm-ecg-library/ ; https://pubmed.ncbi.nlm.nih.gov/29939537/
- **Carried over.** The shared period does only the exchange and publishes the image; no device code runs in it. Each device's code, guards included, runs as its own unit with its own deadline, normally triggered by the exchange; if the trigger does not come in time the unit runs anyway on its last inputs and applies its guard outputs (escape). A unit that overruns loses only its own slot and its outputs stay at the last or guard value. Guards are declared beside the device they read, and the supervising code is told afterwards.
- **Touches.** D4, D6, D1, D13.
- **Cost.** More threads, or a time-slicing mechanism inside the cycle. Possibly one period of delay between a unit and the exchange unless phased with care. A guard over two devices needs a unit owning both. Cutting off a runaway unit is not cheap on an ordinary OS thread (D6 is "only at low cost"; D10 adds Windows). Simulation has to reproduce the scheduling.

J6. Order of service and cue sheets: the core calls, each department knows what the call means

- **In its field.** In a theatre the stage manager calls every cue from one prompt book in a fixed form (warning, standby, go). Each department (lights, sound, flies) holds a cue sheet with only its own part, and answers "standing by". The caller does not know how a cue is carried out. Liturgy has the same split: the Ordinary is the invariable sequence, the Proper is the text that changes with the day, and the rubrics mark the fixed points where the Proper is inserted.
- **Sources.** https://en.wikipedia.org/wiki/Cue_(theatrical) ; https://theatrecrafts.com/pages/home/topics/stage-management/the-prompt-book/ ; https://en.wikipedia.org/wiki/Ordinary_(liturgy) ; https://en.wikipedia.org/wiki/Proper_(liturgy)
- **Carried over.** The core is a short fixed sequence of named calls, for bring-up (identify, configure, read layout, ready) and for each period (inputs in, guards, logic, outputs out), and nothing else. Each device package holds a cue sheet: what it does at each call, empty for most calls. Startup SDO configuration, a layout read from the device and sensors behind an IO-Link port are entries in that device's sheet, not cases in the core; a device answers ready or not ready and the core only collects answers.
- **Touches.** D8, D1, D13, D12.
- **Cost.** The list of calls has to be right early: a device needing a moment the sequence lacks is a core change. Order among devices within one call needs a neutral rule. A slow sheet entry holds that call for every device (no D6 containment by itself).

J7. Facets instead of kinds

- **In its field.** Enumerative library schemes list every subject in advance and need a revision for a new one. Ranganathan's Colon Classification lists a few small facets and builds a subject's class by combining them; "hospitality" is its capacity to take a new subject at its proper place without revising the schedule. Few schemes are purely faceted; most mix the two.
- **Sources.** https://en.wikipedia.org/wiki/Faceted_classification ; https://ebooks.inflibnet.ac.in/lisp2/chapter/species-of-bibliographic-classifications-enumerative-and-faceted/
- **Carried over.** The closed set at the port is small facets (has a commanded position; has an enable and fault state; has boolean inputs; has a scalar measurement with a unit), not device kinds. A device model declares in one place which facets it carries; a kind is a named combination of facets, defined outside the core. Client code is written and type-checked per facet, so it is the same for every device carrying that facet; an unforeseen device is a new combination, or at worst one new facet.
- **Touches.** D7 and its known gap, D9, D1.
- **Cost.** Cutting facets is harder than naming kinds, and a wrong cut shows late. Clients must handle a device lacking a facet. A capability that is truly new still needs a new facet (port, protocol, client), only less often. The decision "closed kinds" would be re-read as "closed facets".

J8. The specimen is the source: an exploratory core, device support as selection

- **In its field.** Kirschner and Gerhart's facilitated variation: the core processes of animals have stayed conserved because they deconstrain what attaches to them. Two of the properties named: weak regulatory linkage (links between core processes are regulatory and easily made or changed) and exploratory behaviour (a core process generates many outcomes, and the ones the surroundings stabilise are kept, so a new structure is served without a change to the process). In taxonomy a name is anchored to one physical type specimen and descriptions defer to it.
- **Sources.** https://www.nationalacademies.org/read/11790/chapter/6 ; https://pmc.ncbi.nlm.nih.gov/articles/PMC33871 ; https://en.wikipedia.org/wiki/Facilitated_variation . The type-specimen point is from background knowledge, not searched.
- **Carried over.** Every device is treated the way the brief's safety PLC is: at startup the core explores, reading each device's identity and its own description of its entries and layout, and builds a full generic picture with no device knowledge. Support for a device model is then selection data in that model's package: which discovered entries bind to which kind, with name and scale, plus the startup writes. Code is written only for behaviour that selection cannot state.
- **Touches.** D9, D8, D1, D12, D13.
- **Cost.** Startup is longer and depends on what a device can report. Simulation needs recorded specimens in place of hardware (D5), a second copy unless generated from the device. A device that describes itself poorly needs overrides. The selection format becomes a small language that itself grows.

## Other titles

J9. Shared digits, owned digits (Harmonized System: six digits international, further digits national): a kind is a shared prefix every client can use; each machine repo subdivides below it.
J10. Tier One and Tier Two typing (emergency resource typing: category, kind, type as minimum capability): shared kinds carry capability levels; a machine may define local kinds beside them.
J11. Transposed parts (transposing instruments: same written note, same fingering across a family): each device package converts unit, scale and sign to the kind's notation, so client code never differs.
J12. Model local rules (golf): the generic part publishes pre-written optional extensions, each with a stated purpose; a machine adopts by reference and may not rewrite a core rule.
J13. Articles and annexes with tacit acceptance (maritime conventions): shared code split into rarely amended articles (the period) and technical annexes (tables, kinds) whose changes take effect unless a machine's tests object.
J14. Support and infill, shearing layers (Habraken; Brand): packages laid out by rate of change, dependencies only from fast to slow, repos cut along the layers.
J15. Privileging and proctoring (hospitals): a new device package first runs proctored on a machine (reads, outputs withheld or limited) before it gets full privileges.
J16. Precedence by date of arrival (Vienna 1815): order of devices within the period fixed by one neutral rule such as bus position, so no device needs a named place in the core.
J17. Commander's intent (mission command): the core sends target states; each device decides its own sequence to reach them.
J18. Corner castings (ISO container): the core touches four standard points of a device (identity, bytes in, bytes out, health) and never opens the box; the manifest for clients travels separately.
J19. Card text beats rulebook (card-game golden rule): core behaviour is a default that a device package may override for itself, for one named situation only.
J20. Closed-class and open-class words (linguistics): a small closed grammar of verbs (enable, stop, read, write, subscribe); device vocabulary is open and enters without touching the grammar.
J21. Bow-tie waist (metabolism): many device forms in, many client forms out, a few shared "currencies" between; only the waist is shared, and it is the known fragile point.
J22. Box rule or one-design, per kind (yacht classes): decide per kind whether devices must behave identically or only fit stated limits.
J23. Certified to the rule then in force (metre-class yachts): a device package is pinned to the core version it was certified against, and the core keeps old rule versions alive.

## Searches run

No name from the brief was used in any query.

| # | Query (generic terms) | What it turned up |
|---|---|---|
| 1 | facilitated variation, conserved core processes, weak linkage, exploratory behavior | Kirschner and Gerhart: conservation explained by the deconstraint core processes give; properties listed. J8 |
| 2 | numerus clausus, closed list of property rights, rationale, third parties | Information-cost rationale (Merrill and Smith; Hansmann and Kraakman); contrast with contract. J2 |
| 3 | EU New Approach, essential requirements, harmonised standards, presumption of conformity | Law states requirements, standards voluntary, presumption of conformity, self-certification. J3 |
| 4 | open building, supports and infill, levels of decision making | Habraken: two levels of decision and responsibility, infill independent of support. J14 |
| 5 | resource typing: category, kind, type | Kind = broad class, type = minimum capability; national Tier One, local Tier Two. J10 |
| 6 | card game golden rule, card text overrides rules, keyword lifecycle | Golden rule in several games, scoped to the specific situation; nothing on keyword lifecycle. J19 |
| 7 | Ordinary and Proper of the Mass | Invariable texts, variable texts, rubrics mark insertion points. J6 |
| 8 | tacit acceptance procedure, technical annexes | Amendments to annexes enter into force unless objected to; fixed the stalled explicit-acceptance procedure. J13 |
| 9 | Harmonized System, six digits, national subdivisions, residual "other" | Six digits international, national digits below; nothing found on residual lines. J9 |
| 10 | procedure codes: Category III, temporary, sunset, unlisted code | Temporary codes for data collection, five-year archive, preferred over unlisted, conversion to Category I. J4 |
| 11 | genetic code expansion, orthogonal tRNA/synthetase pair | Orthogonality requirement, blank codon per pair, pairs in use. J1 |
| 12 | spinal reflex arc without brain involvement | Reflex closes in the cord; brain informed while it runs; can be modulated. J5 |
| 13 | railway loading gauge, structure gauge | Vehicle profile against infrastructure profile, clearance between; standard gauge series. J3 |
| 14 | stage manager calling cues, standby, go, cue sheets | Three-part call, master list in the prompt book, per-department sheets, acknowledgement. J6 |
| 15 | transposing instruments, same fingering | Parts written transposed so fingering matches written note across a family; recorders as counterexample. J11 |
| 16 | box rule yacht class against one-design, measurement certificate | Box rule, one-design, development classes; certificate as condition of racing; yacht tied to rule in force at first certification. J3, J22, J23 |
| 17 | golf model local rules | Pre-written rules with stated purpose, adopted by a committee; may not waive a core rule. J12 |
| 18 | faceted classification against enumerative, new subjects | Enumerative schemes cannot build numbers for new subjects; faceted ones can; most schemes mix. J7 |
| 19 | pace layering, shearing layers | Six layers by lifespan; slow constrains fast; fast must not be blocked by slow. J14 |
| 20 | closed-class and open-class words | Function words few and stable; content words take all new vocabulary. J20 |
| 21 | bow-tie architecture in biology | Conserved narrow core between varied inputs and outputs; evolvable, fragile at the waist. J21 |
| 22 | hospital credentialing, privileging for a new procedure, proctoring | Criteria set before a privilege exists; proctored period for new or expanded privileges. J15 |
| 23 | Congress of Vienna, diplomatic precedence by date of arrival | Rank by date of official notification of arrival; still in the 1961 convention. J16 |
| 24 | fingerspelling, lexicalised signs | Fingerspelling as the route for concepts with no sign; contraction into sign-like forms. J4 |
| 25 | adaptor hypothesis, tRNA, synthetase, ribosome | Hypothesis and its confirmation; the experiment named, its result not stated. J1 |
| 26 | mission command, commander's intent, decentralized execution | Central intent, mission-type orders, decentralised execution. J17 |
| 27 | intermodal container corner casting, twistlock | All lifting loads through standard corner fittings; ISO standard 1967. J18 |
| 28 | cardiac escape rhythm, subsidiary pacemakers | Rate hierarchy, overdrive suppression, escape when impulses from above stop. J5 |
