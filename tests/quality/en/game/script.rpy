# Original English evaluation scenes. Each label is an independent vignette.
define mina_name = "Mina"
define kai_name = "Kai"
define mina = Character(mina_name)
define kai = Character(kai_name)
default guest = "Rey"
default fare = 12

label start:
    "The last train had gone. Someone's coffee was still warm."
    mina "Did [guest] leave a message?"
    kai "They left a ticket. Does that count?"
    mina "For where?"
    kai "Here. One way."
    "It was stamped {i}tomorrow{/i}."
    mina "I didn't say they were leaving us."
    kai "You didn't have to."
    mina "Read the back.\nSlowly, this time."
    kai "Oh. They're coming home."
    return

label dev_02:
    "The old lighthouse keeper called everyone kiddo."
    kai "Even your grandmother?"
    mina "Especially my grandmother."
    kai "So when he said it to me, he wasn't being a jerk?"
    mina "He was being my dad."
    "Kai carefully folded the letter of complaint."
    kai "Tell your father I appreciate the welcome."
    mina "Tell him yourself. He's right behind you."
    kai "Morning, sir."
    "The keeper winked. So much for first impressions."
    return

label dev_03:
    "A sign outside the fishmonger's promised FREE SOLE REPAIR."
    kai "Think they can fix my boots?"
    mina "Only if you've stepped on a Dover sole."
    kai "I could use a little soul repair, too."
    mina "Try the music shop. Next door."
    "A saxophone squealed through the wall."
    kai "On second thought, I'll stick to fish."
    mina "You're just angling for a free lunch."
    kai "Is it working?"
    mina "Grab a plate."
    return

label dev_04:
    "The invoice for the clock tower was shorter than expected."
    mina "Parts cost [fare] crowns. What about labor?"
    kai "Put it on my tab."
    mina "You're the one who did the work."
    kai "And I'm the one who broke the clock."
    "The minute hand twitched backward."
    mina "You fixed it, right?"
    kai "Depends how badly you want yesterday back."
    mina "I want my 3 hours of sleep back."
    kai "Then stand clear."
    return

label dev_05:
    "A trapdoor opened under the rug."
    mina "One rope, two ways down."
    kai "The stairs look safe enough."
    mina "Sure. If you're a spider."
    menu:
        "Take the stairs":
            "The third step gave way."
            kai "So much for safe."
        "Climb down the rope":
            "The rope held all the way to the floor."
            mina "Keep your gloves on. There's glass."
    return

label dev_06:
    "The café's new owner had replaced the tip jar with a tiny mailbox."
    kai "What's the catch?"
    mina "You leave a secret. You get a second cup."
    kai "Does it have to be mine?"
    mina "That's between you and the box."
    "Kai slipped in a blank receipt."
    mina "Playing it close to the chest, huh?"
    kai "Hold it up to the light."
    "In a child's cramped handwriting were the words {i}I'm scared of the dark{/i}."
    mina "Make that two cups."
    return

label dev_07:
    "There were 2 chairs outside the clinic and neither was empty."
    mina "It's not that I don't trust the doctor."
    kai "It's the needles?"
    mina "It's the bill."
    kai "I've got you covered."
    mina "Last time you said that, you handed me a towel."
    "Kai produced a battered insurance card."
    kai "Family plan. You're still on it."
    mina "You kept paying after I moved out?"
    kai "Somebody had to."
    return

label dev_08:
    "The curtain was already halfway up."
    kai "Break a leg, Mina."
    mina "After what happened at rehearsal?"
    kai "Fine. Don't break anything."
    "A crash came from the wings."
    mina "That wasn't me."
    kai "That was our understudy."
    mina "Please tell me the understudy's all right."
    kai "Absolutely. Can't say the same for the chandelier."
    "For once, the audience laughed on cue."
    return

# Held out from template tuning.
label holdout_09:
    "Someone had signed the anonymous note."
    kai "It says {i}Yours, always{/i}.\nNo name."
    mina "The ink, Kai. Nobody else uses green."
    kai "You think [guest] wrote it?"
    mina "I think they wanted us to think so."
    "Mina lifted a corner of the envelope with a pencil."
    kai "Is that a fingerprint?"
    mina "A paw print."
    kai "So the cat's out of the bag."
    "A small, indignant meow came from inside it."
    return

label holdout_10:
    "We reached the ferry just as the ramp began to rise."
    mina "The captain owes me a favor."
    kai "And if they don't remember you?"
    mina "Then we swim."
    menu:
        "Call in the favor":
            "The captain waved us aboard without a word."
            kai "Remind me never to bet against you."
        "Wait for the next crossing":
            "We watched the ferry disappear into the fog."
            mina "You know, I was bluffing about the swimming."
    return
