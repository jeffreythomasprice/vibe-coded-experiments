in flight:

I want to define a world / map / game board system. The map will be composed of rooms. Each room will be rendered using the existing procedural generated room code.

We will only place rooms such that the doors line up. When placing a new room we must align doors, but we may rotate the incoming room such that the doors rotate around until we can place it so that doors line up. We are allowed to place a new room such that one of its doors doesn't line up with another existing room, which just forces that door on the new room to be a wall. When this happens we should render the 2 tiles in that room as a "blocked door", which may require us to generate a new sprite to represent that blocked door concept.

We should update our demo code to place one room at random at program start for each of basement, ground floor, and second floor. The user can then draw randomly from the room list and place it at any legal position on the map. This means adjacent to any existing room such that at least one door lines up. The user can see what kidn of room they placing, and where the doors would be as a placeholder graphic. We will not generate the interior of the room and render it with full sprites until the user actually places the room. The user can rotate the room before placement to make a pair of doors line up. Since the next room we're about to place has some requirements on which floors are allowed, we should also display that on screen somewhere, next to the name of the next room. e.g. "Bedroom (Ground Floor, Second Floor)" or "Hallway (Basement, Ground Floor, Second Floor)" or similar.

We should display the text name of the room to be placed next somewhere on screen, maybe hovering over the placeholder graphic. We should render in small text near each already placed room the name of the room type.


todo:


characters, both in-game and portrait art


pathing, move characters through rooms


idle animations while standing, and idle movement wandering around the room they're in