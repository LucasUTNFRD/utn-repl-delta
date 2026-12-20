---------------------------- MODULE Execution -----------------------------
EXTENDS Naturals, FiniteSets

CONSTANT SlotCount
Slots == 1..SlotCount
Workers == 1..2
Hidden == 1..2
Visible == 3
JobIds == Hidden \cup {Visible}

VARIABLES jobs, slots, live, messages, fault, grades, feedback
vars == <<jobs, slots, live, messages, fault, grades, feedback>>

EmptySlot == [phase |-> "free", job |-> 0, worker |-> 0]
NewJob == [phase |-> "queued", generation |-> 0, result |-> 0]

Init ==
    /\ jobs = [j \in JobIds |-> NewJob]
    /\ slots = [s \in Slots |-> EmptySlot]
    /\ live = {}
    /\ messages = {}
    /\ fault = "unused"
    /\ grades = {}
    /\ feedback = {}

SlotBoxes(s) == {box \in live : box.slot = s}
Message(j, g) == [job |-> j, generation |-> g]
Box(s, j, g) == [slot |-> s, job |-> j, generation |-> g]

Claim(s, j, w) ==
    /\ slots[s].phase = "free"
    /\ \A other \in Slots : slots[other].worker # w
    /\ jobs[j].phase = "queued"
    /\ jobs[j].generation < 2
    /\ j = Visible => \A h \in Hidden : jobs[h].phase # "queued"
    /\ slots' = [slots EXCEPT ![s] = [phase |-> "leased", job |-> j, worker |-> w]]
    /\ jobs' = [jobs EXCEPT ![j].phase = "assigned", ![j].generation = @ + 1]
    /\ UNCHANGED <<grades, feedback, live, messages, fault>>

Start(s) ==
    /\ slots[s].phase = "leased"
    /\ LET j == slots[s].job
       IN live' = live \cup {Box(s, j, jobs[j].generation)}
    /\ slots' = [slots EXCEPT ![s].phase = "running"]
    /\ UNCHANGED <<grades, feedback, jobs, messages, fault>>

Finish(s) ==
    /\ slots[s].phase = "running"
    /\ LET j == slots[s].job
           box == Box(s, j, jobs[j].generation)
       IN /\ box \in live
          /\ live' = live \ {box}
          /\ messages' = messages \cup {Message(j, jobs[j].generation)}
    /\ UNCHANGED <<grades, feedback, jobs, slots, fault>>

Complete(s, m) ==
    /\ slots[s].phase = "running"
    /\ LET j == slots[s].job
       IN /\ m.job = j
          /\ m.generation = jobs[j].generation \* GENERATION_GUARD
          /\ SlotBoxes(s) = {}
          /\ jobs' = [jobs EXCEPT ![j].phase = "result", ![j].result = m.generation]
    /\ slots' = [slots EXCEPT ![s] = EmptySlot]
    /\ grades' = IF m.job \in Hidden THEN grades \cup {m} ELSE grades
    /\ feedback' = IF m.job = Visible THEN feedback \cup {m} ELSE feedback
    /\ UNCHANGED <<live, messages, fault>>

Active(s) == slots[s].phase \in {"leased", "running"}

Expire(s) ==
    /\ Active(s)
    /\ (fault = "unused" \/ jobs[slots[s].job].generation = 2)
    /\ slots' = [slots EXCEPT ![s].phase = "cleaning"]
    /\ fault' = "used"
    /\ UNCHANGED <<grades, feedback, jobs, live, messages>>

Crash ==
    /\ fault = "unused"
    /\ \E s \in Slots : Active(s)
    /\ slots' = [s \in Slots |->
         IF Active(s) THEN [slots[s] EXCEPT !.phase = "cleaning"] ELSE slots[s]]
    /\ fault' = "offline"
    /\ UNCHANGED <<grades, feedback, jobs, live, messages>>

Restart ==
    /\ fault = "offline"
    /\ fault' = "used"
    /\ UNCHANGED <<grades, feedback, jobs, slots, live, messages>>

Stop(s) ==
    /\ slots[s].phase = "cleaning"
    /\ SlotBoxes(s) # {}
    /\ live' = live \ SlotBoxes(s)
    /\ UNCHANGED <<grades, feedback, jobs, slots, messages, fault>>

Release(s) ==
    /\ slots[s].phase = "cleaning"
    /\ SlotBoxes(s) = {} \* CLEANUP_GUARD
    /\ LET j == slots[s].job
       IN jobs' = [jobs EXCEPT ![j].phase = IF jobs[j].generation = 2 THEN "review" ELSE "queued"]
    /\ slots' = [slots EXCEPT ![s] = EmptySlot]
    /\ UNCHANGED <<grades, feedback, live, messages, fault>>

Quarantine(s) ==
    /\ slots[s].phase = "cleaning"
    /\ SlotBoxes(s) # {}
    /\ LET j == slots[s].job
       IN jobs' = [jobs EXCEPT ![j].phase = "review"]
    /\ slots' = [slots EXCEPT ![s] = [EmptySlot EXCEPT !.phase = "quarantined"]]
    /\ UNCHANGED <<grades, feedback, live, messages, fault>>

ReviewUnrunnable(j) ==
    /\ jobs[j].phase = "queued"
    /\ \A s \in Slots : slots[s].phase = "quarantined"
    /\ jobs' = [jobs EXCEPT ![j].phase = "review"]
    /\ UNCHANGED <<grades, feedback, slots, live, messages, fault>>

Terminal == \A j \in JobIds : jobs[j].phase \in {"result", "review"}

Idle ==
    /\ (Terminal \/ fault = "offline")
    /\ UNCHANGED vars

Work ==
    \/ Restart
    \/ /\ fault # "offline"
       /\ \/ Crash
          \/ \E j \in JobIds : ReviewUnrunnable(j)
          \/ \E s \in Slots :
                 \/ Start(s) \/ Finish(s) \/ Expire(s)
                 \/ Stop(s) \/ Release(s) \/ Quarantine(s)
                 \/ \E j \in JobIds, w \in Workers : Claim(s, j, w)
                 \/ \E m \in messages : Complete(s, m)

Next == Work \/ Idle

ExecutionSpec == Init /\ [][Next]_vars /\ WF_vars(Work)

ExecutionSafety ==
    /\ Cardinality(live) <= SlotCount
    /\ \A a, b \in live : (a.slot = b.slot \/ a.job = b.job) => a = b
    /\ \A j \in JobIds :
        Cardinality({s \in Slots : slots[s].job = j}) =
            (IF jobs[j].phase = "assigned" THEN 1 ELSE 0)

ResultsFor(ids) ==
    {Message(j, jobs[j].result) : j \in {id \in ids : jobs[id].phase = "result"}}

ResultSafety ==
    /\ \A j \in JobIds :
        IF jobs[j].phase = "result"
        THEN /\ jobs[j].result = jobs[j].generation
             /\ Message(j, jobs[j].result) \in messages
        ELSE jobs[j].result = 0
    /\ grades = ResultsFor(Hidden)
    /\ feedback = ResultsFor({Visible})

ExecutionProgress == <>Terminal
=============================================================================
