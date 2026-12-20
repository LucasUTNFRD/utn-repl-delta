------------------------------ MODULE Grader ------------------------------
EXTENDS Naturals, FiniteSets

Open == 1
Close == 3
Tabs == 1..2

Original == [key |-> <<"Alice", 1>>, sourceBytes |-> "x"]
Competitors == {Original,
                [key |-> <<"Alice", 1>>, sourceBytes |-> "y"],
                [key |-> <<"Alice", 2>>, sourceBytes |-> "x"],
                [key |-> <<"Bob", 1>>, sourceBytes |-> "x"]}

VARIABLES now, request, tab, attempts, jobs
vars == <<now, request, tab, attempts, jobs>>

Ready == [phase |-> "ready", statement |-> 0, reply |-> {}, retried |-> FALSE, lost |-> {}]
Init ==
    /\ now = 0
    /\ request \in {<<Original, other>> : other \in Competitors}
    /\ tab = [t \in Tabs |-> Ready]
    /\ attempts = {}
    /\ jobs = {}

Existing(t) == {a \in attempts : a.key = request[t].key}

Tick ==
    /\ now < Close + 1
    /\ now' = now + 1
    /\ UNCHANGED <<request, tab, attempts, jobs>>

Admit(t) ==
    /\ tab[t].phase = "ready"
    /\ Existing(t) = {}
    /\ Open <= now /\ now < Close
    /\ tab' = [tab EXCEPT ![t].phase = "pending", ![t].statement = now]
    /\ UNCHANGED <<now, request, attempts, jobs>>

Outside(t) ==
    /\ tab[t].phase = "ready"
    /\ Existing(t) = {}
    /\ (now < Open \/ now >= Close)
    /\ tab' = [tab EXCEPT ![t].phase = "outside", ![t].statement = now]
    /\ UNCHANGED <<now, request, attempts, jobs>>

Commit(t) ==
    /\ tab[t].phase = "pending"
    /\ Existing(t) = {}
    /\ LET a == [id |-> t, key |-> request[t].key, sourceBytes |-> request[t].sourceBytes,
                 admitted |-> tab[t].statement]
       IN /\ attempts' = attempts \cup {a}
          /\ jobs' = jobs \cup {[id |-> t, input |-> a]}
          /\ tab' = [tab EXCEPT ![t].phase = "sending", ![t].reply = {a}]
    /\ UNCHANGED <<now, request>>

Resolve(t) ==
    /\ tab[t].phase \in {"ready", "pending"}
    /\ \E a \in Existing(t) :
        tab' = IF a.sourceBytes = request[t].sourceBytes
               THEN [tab EXCEPT ![t].phase = "sending", ![t].reply = {a}]
               ELSE [tab EXCEPT ![t].phase = "conflict"]
    /\ UNCHANGED <<now, request, attempts, jobs>>

Retry(t) ==
    /\ tab[t].phase \in {"pending", "sending"}
    /\ ~tab[t].retried
    /\ tab' = [tab EXCEPT ![t] = [Ready EXCEPT !.retried = TRUE, !.lost = tab[t].reply]]
    /\ UNCHANGED <<now, request, attempts, jobs>>

Acknowledge(t) ==
    /\ tab[t].phase = "sending"
    /\ tab' = [tab EXCEPT ![t].phase = "received"]
    /\ UNCHANGED <<now, request, attempts, jobs>>

Done ==
    /\ now = Close + 1
    /\ \A t \in Tabs : tab[t].phase \in {"received", "outside", "conflict"}
    /\ UNCHANGED vars

Next == Tick \/ Done \/ (\E t \in Tabs :
    Admit(t) \/ Outside(t) \/ Commit(t) \/ Resolve(t) \/ Retry(t) \/ Acknowledge(t))

ReceiptSpec == Init /\ [][Next]_vars /\ WF_vars(Next)

ReceiptProgress == <>ENABLED Done

WindowSafety ==
    /\ \A t \in Tabs : tab[t].phase = "pending" => tab[t].statement \in Open..(Close-1)
    /\ \A a \in attempts : a.admitted \in Open..(Close-1)

ReceiptSafety ==
    /\ \A a, b \in attempts : (a.key = b.key \/ a.id = b.id) => a = b
    /\ jobs = {[id |-> a.id, input |-> a] : a \in attempts}
    /\ \A t \in Tabs :
        /\ tab[t].lost # {} =>
            /\ tab[t].lost = Existing(t)
            /\ tab[t].phase \in {"ready", "sending", "received"}
        /\ tab[t].phase \in {"sending", "received"} =>
            /\ Cardinality(tab[t].reply) = 1
            /\ tab[t].reply = Existing(t)
            /\ \A a \in tab[t].reply : a.sourceBytes = request[t].sourceBytes
        /\ tab[t].phase = "outside" =>
            tab[t].statement \notin Open..(Close-1)
        /\ tab[t].phase = "conflict" =>
            \E a \in Existing(t) : a.sourceBytes # request[t].sourceBytes
=============================================================================
