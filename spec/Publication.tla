--------------------------- MODULE Publication -----------------------------
EXTENDS Naturals, Sequences, FiniteSets

Attempts == 1..4
Points == <<40, 95, 95, 0>>

VARIABLES results, best, outbox, settled, observed, phase, lost, duplicate, closed, service
vars == <<results, best, outbox, settled, observed, phase, lost, duplicate, closed, service>>

Init ==
    /\ results = <<>>
    /\ best = 0
    /\ outbox = <<>>
    /\ settled = 0
    /\ observed = <<>>
    /\ phase = "ready"
    /\ lost = FALSE
    /\ duplicate = FALSE
    /\ closed = FALSE
    /\ service = "healthy"

Committed == {results[i] : i \in 1..Len(results)}
Improvement(a) == IF best = 0 THEN TRUE ELSE Points[a] > Points[best]

Improve(a) ==
    /\ Improvement(a) \* BEST_SCORE_GUARD
    /\ best' = a
    /\ outbox' = Append(outbox, a)

Keep(a) ==
    /\ ~Improvement(a)
    /\ best' = IF Points[a] = Points[best] /\ a < best THEN a ELSE best
    /\ UNCHANGED outbox

Result(a) ==
    /\ a \notin Committed
    /\ results' = Append(results, a)
    /\ Improve(a) \/ Keep(a)
    /\ UNCHANGED <<settled, observed, phase, lost, duplicate, closed, service>>

Duplicate(a) ==
    /\ a \in Committed
    /\ ~duplicate
    /\ duplicate' = TRUE
    /\ UNCHANGED <<results, best, outbox, settled, observed, phase, lost, closed, service>>

Close ==
    /\ ~closed
    /\ closed' = TRUE
    /\ UNCHANGED <<results, best, outbox, settled, observed, phase, lost, duplicate, service>>

PendingAttempt == outbox[settled + 1]

Send ==
    /\ phase = "ready"
    /\ settled < Len(outbox)
    /\ phase' = "sending"
    /\ UNCHANGED <<results, best, outbox, settled, observed, lost, duplicate, closed, service>>

Apply ==
    /\ phase = "sending"
    /\ observed' = Append(observed, Points[PendingAttempt])
    /\ phase' = "applied"
    /\ UNCHANGED <<results, best, outbox, settled, lost, duplicate, closed, service>>

Acknowledge ==
    /\ phase = "applied"
    /\ phase' = "ready"
    /\ settled' = settled + 1
    /\ UNCHANGED <<results, best, outbox, observed, lost, duplicate, closed, service>>

LoseReply ==
    /\ phase \in {"sending", "applied"}
    /\ ~lost
    /\ lost' = TRUE
    /\ phase' = "uncertain"
    /\ UNCHANGED <<results, best, outbox, settled, observed, duplicate, closed, service>>

Reconcile ==
    /\ phase = "uncertain"
    /\ Len(observed) = settled + 1
    /\ observed[settled + 1] = Points[PendingAttempt]
    /\ phase' = "ready"
    /\ settled' = settled + 1
    /\ UNCHANGED <<results, best, outbox, observed, lost, duplicate, closed, service>>

Review ==
    /\ phase = "uncertain"
    /\ phase' = "review"
    /\ UNCHANGED <<results, best, outbox, settled, observed, lost, duplicate, closed, service>>

Outage ==
    /\ service = "healthy"
    /\ service' = "offline"
    /\ UNCHANGED <<results, best, outbox, settled, observed, phase, lost, duplicate, closed>>

Recover ==
    /\ service = "offline"
    /\ service' = "restored"
    /\ UNCHANGED <<results, best, outbox, settled, observed, phase, lost, duplicate, closed>>

Terminal ==
    /\ closed
    /\ Committed = Attempts
    /\ phase = "review" \/ settled = Len(outbox)

Idle ==
    /\ Terminal \/ service = "offline"
    /\ UNCHANGED vars

Work ==
    \/ \E a \in Attempts : Result(a) \/ Duplicate(a)
    \/ Close
    \/ Outage
    \/ Recover
    \/ /\ service # "offline"
       /\ Send \/ Apply \/ Acknowledge \/ LoseReply \/ Reconcile \/ Review

Next == Work \/ Idle

PublicationSpec == Init /\ [][Next]_vars /\ WF_vars(Work)

ResultSafety ==
    /\ Len(results) = Cardinality(Committed)
    /\ IF Committed = {}
       THEN best = 0
       ELSE /\ best \in Committed
            /\ \A a \in Committed :
                \/ Points[best] > Points[a]
                \/ Points[best] = Points[a] /\ best <= a

RECURSIVE Improvements(_)
Improvements(order) ==
    IF order = <<>> THEN <<>>
    ELSE LET a == order[Len(order)]
             earlier == SubSeq(order, 1, Len(order) - 1)
         IN IF \A i \in 1..Len(earlier) : Points[a] > Points[earlier[i]]
            THEN Append(Improvements(earlier), a)
            ELSE Improvements(earlier)

PublicationSafety ==
    /\ outbox = Improvements(results)
    /\ \A i, j \in 1..Len(outbox) : i < j => Points[outbox[i]] < Points[outbox[j]]
    /\ settled <= Len(observed)
    /\ Len(observed) <= Len(outbox)
    /\ Len(observed) <= settled + 1
    /\ observed = [i \in 1..Len(observed) |-> Points[outbox[i]]]
    /\ phase = "applied" => Len(observed) = settled + 1
    /\ phase \in {"ready", "sending"} => Len(observed) = settled
    /\ phase # "ready" => settled < Len(outbox)

PublicationProgress ==
    /\ <>Terminal
    /\ \A i \in 1..Cardinality(Attempts) :
        (i <= Len(outbox)) ~> (i <= settled \/ phase = "review")
=============================================================================
